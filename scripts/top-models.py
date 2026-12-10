#!/usr/bin/env python3
"""Select the top N most popular models (1 per family) from Eden AI's Observatory
leaderboard, enriched with routable IDs and capabilities from `lmodels --raw`.
"""

import argparse
from datetime import datetime, timedelta, timezone
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import urllib.request


def fetch_json(url: str) -> dict:
    req = urllib.request.Request(url, headers={"User-Agent": "llmutils-top-models"})
    with urllib.request.urlopen(req, timeout=30) as resp:
        return json.load(resp)


def fetch_models_catalog(base_url: str) -> list[dict]:
    lmodels = shutil.which("lmodels")
    if not lmodels:
        local = Path(__file__).resolve().parent.parent / "target" / "debug" / "lmodels"
        lmodels = str(local) if local.is_file() else None
    if lmodels:
        out = subprocess.check_output([lmodels, "--raw", "--base-url", base_url], text=True)
        return json.loads(out).get("data", [])
    return fetch_json(f"{base_url.rstrip('/')}/models").get("data", [])


def norm(name: str) -> str:
    leaf = name.split("/")[-1].lower()
    leaf = re.sub(r"^(zai|qwen|meta|mistral|anthropic|openai|google|deepseek)\.", "", leaf)
    return re.sub(r"[-._]", "", leaf)


def family_of(name: str) -> str:
    leaf = name.split("/")[-1].lower()
    leaf = re.sub(r"^(zai|qwen|meta|mistral|anthropic|openai|google|deepseek)\.", "", leaf)
    match = re.match(r"([a-z]+)", leaf)
    return match.group(1) if match else leaf


def select_top_models(
    obs: list[dict], catalog: list[dict], max_models: int, min_uptime: float
) -> list[dict]:
    by_id = {m["id"]: m for m in catalog if isinstance(m, dict) and "id" in m}
    by_lower = {k.lower(): v for k, v in by_id.items()}
    by_norm = {norm(k): v for k, v in by_id.items() if not k.startswith("~")}

    def resolve(provider: str, name: str) -> dict | None:
        for cand in (f"{provider}/{name}", name, name.split("/")[-1]):
            if cand in by_id:
                return by_id[cand]
            if cand.lower() in by_lower:
                return by_lower[cand.lower()]
        return by_norm.get(norm(name))

    picked, seen = [], set()
    for row in sorted(obs, key=lambda r: r.get("usage_share") or 0.0, reverse=True):
        if (row.get("uptime") or 0.0) < min_uptime:
            continue
        model_name, provider = row.get("model") or "", row.get("provider") or ""
        fam = family_of(model_name)
        if fam in seen:
            continue
        meta = resolve(provider, model_name)
        if not meta:
            continue
        seen.add(fam)
        picked.append({
            "id": meta["id"],
            "family": fam,
            "provider": provider,
            "usage_share": round((row.get("usage_share") or 0.0) * 100, 2),
            "uptime": round((row.get("uptime") or 0.0) * 100, 2),
            "capabilities": meta.get("capabilities") or {},
        })
        if len(picked) >= max_models:
            break
    return picked


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--base-url", default=os.environ.get("LLMUTILS_BASE_URL", "https://api.edenai.run/v3"))
    parser.add_argument("--max-models", type=int, default=int(os.environ.get("MAX_MODELS", "10")))
    parser.add_argument("--days", type=int, default=int(os.environ.get("DAYS", "30")))
    parser.add_argument("--min-uptime", type=float, default=float(os.environ.get("MIN_UPTIME", "0.95")))
    parser.add_argument("--tsv", action="store_true", help="Print a human-readable TSV table")
    args = parser.parse_args()

    now = datetime.now(timezone.utc).replace(microsecond=0)
    begin = (now - timedelta(days=args.days)).strftime("%Y-%m-%dT%H:%M:%SZ")
    end = now.strftime("%Y-%m-%dT%H:%M:%SZ")

    obs_url = f"{args.base_url.rstrip('/')}/observatory/models?begin={begin}&end={end}&top_n=80"
    obs = fetch_json(obs_url).get("response", [])
    catalog = fetch_models_catalog(args.base_url)
    picked = select_top_models(obs, catalog, args.max_models, args.min_uptime)

    if args.tsv:
        print("FAMILY\tMODEL_ID\tSHARE%\tUPTIME%\tREASON\tSCHEMA\tTOOLS\tMODALITIES")
        for p in picked:
            c = p["capabilities"]
            mods = ",".join(c.get("input_modalities") or ["text"])
            print(
                f"{p['family']}\t{p['id']}\t{p['usage_share']}\t{p['uptime']}\t"
                f"{c.get('supports_reasoning', False)}\t{c.get('supports_response_schema', False)}\t"
                f"{c.get('supports_tool_choice', False)}\t{mods}"
            )
    else:
        print(json.dumps(picked, indent=2))


if __name__ == "__main__":
    main()
