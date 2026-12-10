#!/usr/bin/env python3
"""Pre-release cross-provider smoke runner for llmutils examples.

Fetches top models via scripts/top-models.py (or --models), runs examples/01..10
with capability-aware skipping, optionally runs decide/embed examples (11..14),
and prints a Markdown PASS/FAIL/SKIP matrix.
"""

import argparse
from concurrent.futures import ThreadPoolExecutor, as_completed
import json
import os
from pathlib import Path
import subprocess
import sys
import time

REPO = Path(__file__).resolve().parent.parent

# (script_name, required_capabilities)
CHAT_EXAMPLES: list[tuple[str, tuple[str, ...]]] = [
    ("01-commit-msg.sh", ()),
    ("02-explain-error.sh", ()),
    ("03-reasoning-tee.sh", ()),
    ("04-log-triage.sh", ("schema",)),
    ("05-pr-review-json.sh", ("schema",)),
    ("06-extract-csv.sh", ("schema",)),
    ("07-multimodal-bug-triage.sh", ("schema", "image")),
    ("08-pdf-invoice.sh", ("schema", "file")),
    ("09-multi-file-review.sh", ("schema",)),
    ("10-tool-loop-weather.sh", ("tools",)),
]


def supports(caps: dict, reqs: tuple[str, ...]) -> str | None:
    if not caps:
        return None
    modalities = set(caps.get("input_modalities") or ["text"])
    for req in reqs:
        if req == "schema" and not caps.get("supports_response_schema", False):
            return "no-schema"
        if req == "tools" and not caps.get("supports_tool_choice", False):
            return "no-tools"
        if req in ("image", "file") and req not in modalities:
            return f"no-{req}"
    return None


def run_script(script: Path, env: dict[str, str], timeout: int) -> tuple[str, float, str]:
    t0 = time.monotonic()
    try:
        proc = subprocess.run(
            [str(script)],
            env=env,
            stdin=subprocess.DEVNULL,
            capture_output=True,
            text=True,
            timeout=timeout,
            cwd=REPO,
        )
    except subprocess.TimeoutExpired:
        return "FAIL", time.monotonic() - t0, f"timeout after {timeout}s"
    dt = time.monotonic() - t0
    if proc.returncode == 0 and proc.stdout.strip():
        return "PASS", dt, ""
    detail = (proc.stderr or proc.stdout).strip().splitlines()
    msg = detail[-1][:140] if detail else f"exit {proc.returncode} (empty stdout)"
    return "FAIL", dt, msg


def load_models(args: argparse.Namespace) -> list[dict]:
    if args.models:
        return [{"id": m.strip(), "capabilities": {}} for m in args.models.split(",") if m.strip()]
    if args.models_json:
        return json.loads(Path(args.models_json).read_text())
    cmd = [
        sys.executable,
        str(REPO / "scripts" / "top-models.py"),
        "--base-url",
        args.base_url,
        "--max-models",
        str(args.max_models),
    ]
    return json.loads(subprocess.check_output(cmd, text=True))


def run_model_suite(
    model: dict, base_env: dict[str, str], timeout: int, only: set[str] | None
) -> tuple[str, dict[str, str], list[str]]:
    mid = model["id"]
    caps = model.get("capabilities") or {}
    env = {**base_env, "LLMUTILS_MODEL": mid}
    row: dict[str, str] = {}
    failures: list[str] = []
    for name, reqs in CHAT_EXAMPLES:
        tag = name[:2]
        if only and tag not in only:
            continue
        reason = supports(caps, reqs)
        if reason:
            row[tag] = f"SKIP({reason})"
            continue
        status, dt, msg = run_script(REPO / "examples" / name, env, timeout)
        row[tag] = f"{status}({dt:.1f}s)"
        print(f"  [{status}] {mid:<28} {name:<28} {dt:5.1f}s {msg}", flush=True)
        if status == "FAIL":
            failures.append(f"{mid} / {name}: {msg}")
    return mid, row, failures


def run_extra_suite(base_env: dict[str, str], base_url: str, timeout: int) -> list[str]:
    failures: list[str] = []
    decide_env = dict(base_env)
    if "edenai.run" in base_url and "LDECIDE_PROVIDER" not in decide_env:
        decide_env["LDECIDE_PROVIDER"] = "jev"
        decide_env["LLMUTILS_BASE_URL"] = f"{base_url.rstrip('/')}/alpha"
    for name, env in [
        ("11-decide-route.sh", decide_env),
        ("12-parallel-jsonl-decide.sh", decide_env),
        ("13-embed-batch.sh", base_env),
        ("14-semantic-rag.sh", base_env),
    ]:
        status, dt, msg = run_script(REPO / "examples" / name, env, timeout)
        print(f"  [{status}] {'(extra)':<28} {name:<28} {dt:5.1f}s {msg}", flush=True)
        if status == "FAIL":
            failures.append(f"extra / {name}: {msg}")
    return failures


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--base-url", default=os.environ.get("LLMUTILS_BASE_URL", "https://api.edenai.run/v3"))
    parser.add_argument("--max-models", type=int, default=10)
    parser.add_argument("--models", help="Comma-separated model IDs (skips top-models.py)")
    parser.add_argument("--models-json", help="Path to JSON from top-models.py")
    parser.add_argument("--only", help="Comma-separated example prefixes, e.g. 01,04,10")
    parser.add_argument("--jobs", type=int, default=4, help="Parallel model workers")
    parser.add_argument("--timeout", type=int, default=90, help="Per-example timeout in seconds")
    parser.add_argument("--release", action="store_true", help="Use target/release binaries")
    parser.add_argument("--skip-extra", action="store_true", help="Skip examples 11..14 (decide/embed)")
    args = parser.parse_args()

    bin_dir = REPO / "target" / ("release" if args.release else "debug")
    base_env = dict(os.environ)
    base_env["PATH"] = f"{bin_dir}:{base_env.get('PATH', '')}"
    base_env["LLMUTILS_BASE_URL"] = args.base_url
    only = {s.strip() for s in args.only.split(",") if s.strip()} if args.only else None

    models = load_models(args)
    print(f"Running smoke suite across {len(models)} model(s) on {args.base_url}...\n", flush=True)
    results: dict[str, dict[str, str]] = {}
    failures: list[str] = []

    with ThreadPoolExecutor(max_workers=max(1, args.jobs)) as pool:
        futs = [pool.submit(run_model_suite, m, base_env, args.timeout, only) for m in models]
        for fut in as_completed(futs):
            mid, row, fails = fut.result()
            results[mid] = row
            failures.extend(fails)

    if not args.skip_extra and not only:
        failures.extend(run_extra_suite(base_env, args.base_url, args.timeout))

    cols = [name[:2] for name, _ in CHAT_EXAMPLES if not only or name[:2] in only]
    print("\n| Model | " + " | ".join(cols) + " |")
    print("|---|" + "|".join("---" for _ in cols) + "|")
    for m in models:
        mid = m["id"]
        row = results.get(mid, {})
        print(f"| `{mid}` | " + " | ".join(row.get(c, "-") for c in cols) + " |")

    if failures:
        print(f"\n{len(failures)} failure(s):")
        for f in failures:
            print(f"  - {f}")
        return 1
    print("\nAll executed smoke checks passed!")
    return 0


if __name__ == "__main__":
    sys.exit(main())
