# Pod 路径诊断

在发送端主机 `east` 上，`--diagnose west` 只使用本地观测信息，不发送探测包。该选项不能与 `--apply` 或 `--plan` 同时使用。

```sh
hybridscale boots --topology topology.json --node east --diagnose west
```

`report` 涵盖本机**所有**已批准的对端。`path` 补充了指定对端的路径信息：

* `selected` 表示该对端是否被选为其 Pod 子网精确前缀的主路由节点。路由缺失可能是因为仍在等待批准、策略过滤或观测不完整。请按[路由指南](route-lifecycle.md)分别核对通告、授权和对端的路由表。
* `peer_transport` 表示近期与对端通信时的 Tailscale 传输方式或状态：`direct`、`peer_relay`、`relay`、`offline` 或 `unknown`。空闲对端的默认中继节点不能证明流量经过了中继。与对端直连也不能证明它正在为该子网转发流量。
* `tunnel_mtu` 和 `bridge_mtu` 是本地链路的 MTU 上限。实际路径的 MTU 可能更小。仅凭超时无法测出 MTU。

## 补充一个方向的测量数据

用 `--evidence east-to-west.json` 提供与该方向流量相符的证据。例如，某路由器针对一个 1400 字节的 IP 报文报告 MTU 为 1280：

```json
{
  "source_node": "east",
  "target_node": "west",
  "path_mtu": 1280,
  "packet_size": 1400
}
```

将这段 JSON 保存为 `east-to-west.json`，在 `east` 上重新诊断：

```sh
hybridscale boots --topology topology.json --node east --diagnose west \
  --evidence east-to-west.json
```

使用上述测量值时，`report.findings` 包含以下条目：

```json
{
  "level": "drift",
  "check": "mtu",
  "message": "east -> west: 1400-byte IP packet exceeds path MTU 1280; reduce packet size or review the Pod interface MTU"
}
```

沿同一方向新建连接，对比总长度不超过 1280 字节（**包括 IP 首部**）的报文能否到达。如果较小的报文能到达，请检查发送端 Pod 的 MTU。从 `west` 到 `east` 的反向路径需要单独测量。

源节点名和目标节点名必填。未知的字段请省略。仅根据适用的控制平面授权和策略判定填写 `approved` 和 `policy_permits`。对同一条新连接，比较 `expected_source`（发送端 Pod 的 IPv4 地址）和 `observed_source`（接收端套接字返回的对端地址）。若两者不同，请检查中间代理和两台主机的 NAT 例外规则。

证据由运维人员提供，Boots 不负责采集或签名。诊断使用[审计退出码](audit.md)。退出码为 0 只表示现有证据中未发现故障，不代表已验证端到端连通性。
