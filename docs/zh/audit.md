# 主机审计检查项与退出码

Hat 将 Kubernetes 节点名称与运维人员批准的 Tailscale IPv4 地址匹配，并读取分配给各节点的 IPv4 Pod CIDR。节点授权只取决于策略，与 Kubernetes 标签无关。策略之外的节点不纳入拓扑。清单不完整、缺少已批准的成员或 Pod 网段相互重叠时，Hat 会报错。只有 Hat 成功后才能替换上一份快照。

Boots 检查以下信息：

* `tailscale status --json` 报告的本机身份，以及每个远端子网当前选中的主路由节点。缺少归属证据表示**未知**，不意味着应移除对端。
* 本地网桥路由和远端隧道路由。Boots 还会为每个远端网络选取有代表性的转发源地址，向内核查询选路结果，不发送探测包。查询以远端第一个可用地址为目的地址、本地第二个可用地址为源地址，只抽查一条路径，不覆盖所有地址或报文标记。
* IPv4 `iptables` 的 POSTROUTING 链中带 `k3s-pod-peer` 标记的源地址保留例外规则。每对节点需要一条隧道出口规则和一条网桥出口规则，两条规则都要排除带有 `0x4000/0x4000` 标记、需要为 Service 做地址伪装的报文。参考布局按网段地址排列对端，并将例外规则放在会匹配这些流量的 Tailscale、Flannel 和通用地址伪装规则之前。

用 `--bridge` 和 `--tunnel` 可分别覆盖默认接口 `cni0` 和 `tailscale0`。审计只观察选定的 iptables 后端，不追踪任意链跳转、额外的 nftables 链或其他报文处理程序。它不验证 Headscale 授权、网络策略或端到端可达性。审计通过只说明已检查的状态符合上述布局。

| 退出码 | 含义 |
| --- | --- |
| 0 | 观察到的各项状态均符合预期。 |
| 1 | 无法加载或验证输入。 |
| 2 | 审计完成，发现配置漂移。 |
| 3 | 观测不完整。请查看所有发现项，确认是否同时存在配置漂移。 |

有效的审计调用会将 JSON 报告写到标准输出。命令行用法错误时，诊断信息会写到标准错误。没有输出绝不代表审计通过。拓扑和报告都应作为私有基础设施记录妥善保管。

## 示例：无法读取 NAT 表

本例的 `topology.json` 只包含 `east`（`10.32.1.0/24`）和 `west`（`10.32.2.0/24`）。在 `east` 上执行只读审计：

```sh
hybridscale boots --topology topology.json --node east
```

如果只有 POSTROUTING 链读取失败，命令会返回退出码 3：

```json
{
  "node": "east",
  "peers": 1,
  "findings": [
    {"level": "unknown", "check": "nat", "message": "could not read iptables POSTROUTING"}
  ]
}
```

用同一用户运行 `iptables -w 5 -t nat -S POSTROUTING`，查看底层错误。检查访问权限和选用的后端，再次审计。读不到链不代表链是空的。如果下一份报告只显示 NAT 配置漂移，就可以[预览修复方案](source-preservation.md)。
