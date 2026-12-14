//! Deterministic CLI fixture for the isolated Windows desktop test.
//! Each group has its own executable copy and an independent invocation counter.
fn main() {
    let input = std::env::args().last().unwrap_or_default();
    let base = std::env::current_exe()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf();
    assert!(base.to_string_lossy().contains("panel-wake-"));
    let marker = base.join("fake-round");
    let n = std::fs::read_to_string(&marker)
        .unwrap_or_default()
        .parse::<usize>()
        .unwrap_or_default();
    std::fs::write(&marker, (n + 1).to_string()).unwrap();
    let answer = match base.file_name().unwrap().to_str().unwrap() {
        "wave" => match n {
            0 => {
                r#"!roadmap {\"what\":\"tray-feature\",\"who\":\"team\",\"how\":\"offline\",\"oneLiner\":\"tray-test\"}"#
            }
            1 => {
                r#"!wave-plan {\"title\":\"tray-wave\",\"tasks\":[{\"memberId\":\"wave-worker\",\"instruction\":\"test tray work\"}]}"#
            }
            2 => {
                assert!(input.contains("test tray work"));
                "tray-worker-evidence"
            }
            3 => {
                assert!(input.contains("tray-worker-evidence"));
                r#"!wave-check {\"decision\":\"complete\",\"reason\":\"checked\"}"#
            }
            4 => {
                assert!(input.contains("!precheck"));
                r#"!precheck {\"decision\":\"pass\",\"reason\":\"ready\",\"issues\":[],\"risks\":[]}"#
            }
            _ => panic!("extra wave call"),
        },
        "origin" if n == 0 => {
            r#"!collab {\"group\":\"native-peer\",\"scope\":\"version\",\"question\":\"tray-ask-peer\"}"#
        }
        "origin" if n == 1 => {
            assert!(input.contains("tray-peer-reply"));
            "tray-collaboration-finished"
        }
        "peer" if n == 0 => {
            assert!(input.contains("tray-ask-peer"));
            let id = input
                .split_once("!collab-result {\"requestId\":\"")
                .unwrap()
                .1
                .split('"')
                .next()
                .unwrap();
            assert!(id.len() < 90 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'));
            println!("{}",r#"{"type":"result","subtype":"success","result":"!collab-result {\"requestId\":\"REQUESTID\",\"decision\":\"accept\",\"summary\":\"tray-peer-reply\"}"}"#.replace("REQUESTID",id));
            return;
        }
        _ => panic!("unexpected fixture"),
    };
    println!(
        "{}",
        r#"{"type":"result","subtype":"success","result":"RESULT"}"#.replace("RESULT", answer)
    );
}
