# Marketing Specification

## Purpose

按 [BR-309](../../../docs/reference/business-baseline/06-agents.md#br-309) 停用对外宣传功能，保留历史数据。

## Requirements

### Requirement: 旧入口停用

系统 MUST 禁止通过网页、桌面、旧命令和历史卡片生成、修订、审批或导出项目宣传内容。

#### Scenario: 旧客户端仍在使用

- GIVEN 用户已登录并保留旧链接
- WHEN 用户尝试读取或修改宣传草稿
- THEN 旧 Web 请求返回 410，桌面命令明确提示已停用
- AND 不启动模型，不删除历史数据

#### Scenario: 旧任务仍在排队

- GIVEN 项目之前已创建宣传任务
- WHEN 服务重启
- THEN 未执行的旧宣传任务不再派发
- AND 普通消息中的命令示例与路径不受影响
