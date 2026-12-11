use std::fs;
use std::io::{self, BufReader, Cursor, Read};
use std::path::Path;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use llmutils::attach::encode_base64;
use llmutils::calls::extract_calls;
use llmutils::extract::{ExtractMode, extract_stream};
use llmutils::flags::parse_flags_str;
use proptest::prelude::*;

fn read_fixture(rel: &str) -> Vec<u8> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/testdata").join(rel);
    fs::read(path).unwrap()
}

struct ChunkedReader<'a> {
    data: &'a [u8],
    pos: usize,
    chunks: Vec<usize>,
    idx: usize,
}

impl<'a> ChunkedReader<'a> {
    fn new(data: &'a [u8], chunks: Vec<usize>) -> Self {
        Self { data, pos: 0, chunks, idx: 0 }
    }
}

impl Read for ChunkedReader<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.pos >= self.data.len() {
            return Ok(0);
        }
        let step = self.chunks[self.idx % self.chunks.len()].max(1);
        self.idx += 1;
        let n = step.min(buf.len()).min(self.data.len() - self.pos);
        buf[..n].copy_from_slice(&self.data[self.pos..self.pos + n]);
        self.pos += n;
        Ok(n)
    }
}

fn format_quoted(val: &str) -> String {
    let escaped = val.replace('\\', "\\\\").replace('"', "\\\"");
    format!("\"{escaped}\"")
}

proptest! {
    #[test]
    fn base64_matches_rfc4648_reference(bytes in prop::collection::vec(any::<u8>(), 0..=10_000)) {
        let encoded = encode_base64(&bytes);
        let decoded = STANDARD.decode(&encoded).expect("valid RFC 4648 base64");
        prop_assert_eq!(decoded, bytes);
    }

    #[test]
    fn flags_tokenizer_round_trips_quoted_values(
        pairs in prop::collection::vec(
            ("--[a-z][a-z0-9-]{0,12}", "[a-zA-Z0-9 _#\"'\\\\:=./-]{0,40}"),
            1..=16,
        )
    ) {
        let mut src = String::from("# leading comment\n\n");
        let mut expected = Vec::with_capacity(pairs.len() * 2);
        for (flag, val) in &pairs {
            src.push_str(&format!("{flag} {}\n# mid comment\n", format_quoted(val)));
            expected.push(flag.clone());
            expected.push(val.clone());
        }
        prop_assert_eq!(parse_flags_str(&src), expected);
    }

    #[test]
    fn sse_extract_stream_is_chunk_boundary_invariant(
        chunks in prop::collection::vec(1usize..=16, 1..=32),
        buf_cap in 1usize..=16,
    ) {
        let cases = [
            ("chat/openai_chat_stream.sse", ExtractMode::Text),
            ("chat/openai_responses_stream.sse", ExtractMode::Text),
            ("chat/anthropic_messages_stream.sse", ExtractMode::Text),
            ("think/openai_chat_think.sse", ExtractMode::Thinking),
            ("think/openai_responses_think.sse", ExtractMode::Thinking),
            ("think/anthropic_think.sse", ExtractMode::Thinking),
        ];
        for (fixture, mode) in cases {
            let raw = read_fixture(fixture);
            let mut baseline = Vec::new();
            extract_stream(Cursor::new(&raw), &mut baseline, mode, true).unwrap();

            let reader = BufReader::with_capacity(buf_cap, ChunkedReader::new(&raw, chunks.clone()));
            let mut fragmented = Vec::new();
            extract_stream(reader, &mut fragmented, mode, true).unwrap();
            prop_assert_eq!(fragmented, baseline, "mismatch for {}", fixture);
        }
    }

    #[test]
    fn sse_extract_calls_is_chunk_boundary_invariant(
        chunks in prop::collection::vec(1usize..=16, 1..=32),
        buf_cap in 1usize..=16,
    ) {
        let fixtures = [
            "tools/openai_chat_call.sse",
            "tools/openai_responses_call.sse",
            "tools/anthropic_call.sse",
        ];
        for fixture in fixtures {
            let raw = read_fixture(fixture);
            let baseline = extract_calls(Cursor::new(&raw)).unwrap();

            let reader = BufReader::with_capacity(buf_cap, ChunkedReader::new(&raw, chunks.clone()));
            let fragmented = extract_calls(reader).unwrap();
            prop_assert_eq!(fragmented, baseline, "mismatch for {}", fixture);
        }
    }
}
