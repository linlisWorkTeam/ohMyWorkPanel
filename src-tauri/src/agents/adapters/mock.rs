/// Mock stream as (channel, text) chunks for UI smoke tests.
pub const STREAM_EVENTS: &[(&str, &str)] = &[
    ("thinking", "先快速扫一眼任务上下文…"),
    ("artifact", "$ inspect\n(mock) workspace ready\n"),
    ("final", "已收到任务。"),
    ("final", "我会根据当前群聊上下文进行处理。"),
    ("final", "（这是本地模拟 Agent 的流式回复。）"),
];

/// Deterministic Stage 1 executor: actually check the tiny document, never
/// dispatch an external process. A malformed fixture must produce a failed run.
pub(crate) fn evaluate_fixture(input: &str) -> Result<String, String> {
    let headings = input.lines().filter(|line| line.starts_with("# ")).count();
    if headings != 1 {
        return Err(format!("fixture: expected 1 H1, found {headings}"));
    }
    Ok(format!("fixture: PASS; H1={headings}"))
}
