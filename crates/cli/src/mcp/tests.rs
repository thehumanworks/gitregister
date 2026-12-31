use std::cell::Cell;

use super::*;

// model: McpRead.OnlyAdmittedCallsRead
// REQ-MCP-003: vary the gaps between calls, including bursts across second boundaries.
#[test]
fn only_admitted_calls_read() {
    let start = Instant::now();
    for gap in [0, 1, 37, 49, 50, 51, 999, 1000] {
        let elapsed = Cell::new(0);
        let reads = Cell::new(0);
        let mut call = limited(
            || start + Duration::from_millis(elapsed.get()),
            |_| {
                reads.set(reads.get() + 1);
                Err("missing register")
            },
        );
        let mut admitted = Vec::new();
        // On the second boundary only one slot should reopen if the other 19 are younger.
        let bursts = [0, 999, 1000, 1999, 2000]
            .into_iter()
            .flat_map(|at| std::iter::repeat_n(at, if at == 0 { 1 } else { 25 }));
        let spaced = (0..50).map(|i| 3000 + i * gap);
        for (i, time) in bursts.chain(spaced).enumerate() {
            elapsed.set(time);
            let recent = admitted.iter().filter(|&&t| time - t < 1000).count();
            let page = register_core::mcp::Page {
                offset: 0,
                limit: 20,
            };
            let tool = match i % 2 {
                0 => Tool::ListSessions { page },
                _ => Tool::CommitSessions { commit: None, page },
            };
            let error = call(tool).unwrap_err();
            if recent < 20 {
                admitted.push(time);
                assert_eq!(error, "missing register");
            } else {
                assert!(error.contains("second"));
            }
            assert_eq!(reads.get(), admitted.len());
        }
    }
}
