# 首版三个交付包

新 rebuild-v2，包含 60 题基础候选；旧 ZIP 未恢复。用户代理阶段审核及管理员首审完成，真实用户终审待定，尚未官网提交或 950DT 实测。

| 文件 | 字节 | SHA-256 |
|---|---:|---|
| [cannbench-rebuild-v2-project.zip](cannbench-rebuild-v2-project.zip) | 904532 | `d5764fe1dd09ace01d5c8cbc4138db4ad51e659986502f10b05039d5020b80d2` |
| [cannbench-rebuild-v2-submission.zip](cannbench-rebuild-v2-submission.zip) | 196468 | `fff7968d872dbf9c5acadfaf53082663d61378c59765c1fde192e97bcc1dce0e` |
| [cannbench-rebuild-v2-retrospective.zip](cannbench-rebuild-v2-retrospective.zip) | 218312 | `bdb73fde84ca058bc7eb06e1a16ccda30144dd8d910de9cf67470866db32ac51` |

[外部交付清单](DELIVERY_MANIFEST.json)记录三个包和候选摘要，每个 ZIP 内另有逐文件清单。三个包已通过授权群消息附件接口实际下载，字节及 SHA-256 一致，见 [下载验证](attachment-validation.json)。该下载记录生成于最终包之后，置于包外以避免自引用摘要。

本地统一验证：211 passed、1 strict xfailed；已知 FP16 GridSampler 差异、LaCT 原严格诊断失败、完整尺寸/性能/Ascend 未验证等见 [限制](../evidence/known-limitations.md)。项目包与复盘包保留失败修订历史；提交包只包含当前候选源码、匹配 wheel 和说明，不能把历史拒绝版本用于提交。

复盘包中的框架补丁是 main `861a1f0` 到 `4470366` 的实际改动，已在对应基线上通过 `git apply --check`；不是原失踪补丁。截图通道故障，无真实图片。
