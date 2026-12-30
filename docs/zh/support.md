# 支持范围与故障恢复

Hybridscale 管理主机网络，不负责 Kubernetes 或 VPN 的生命周期。信任根、路由审批和由哪个程序写入规则都由运维人员决定。仅在 Kubernetes 中声明一个 Node 不会让主机自动接入。

| 范围 | 支持的方式 | 验证情况与限制 |
| --- | --- | --- |
| 主机 | Linux amd64，glibc 或 musl，IPv4 | CI 在 Alpine 和 Ubuntu 上运行发布版二进制，在 Debian 上测试 systemd 和 OpenRC 服务生命周期。实际主机升级在 systemd 上验证。OpenRC 启动后的周期调度由运维人员安排。 |
| 路由 | 独立的 Tailscale 守护进程、已批准的子网路由、本地 CNI 网桥 | 在 K3s 和 Headscale 实验环境验证。选中路由不代表数据包送达。不要求使用 K3s VPN 提供程序。 |
| 规则 | 每台主机使用一种 iptables 前端及匹配的恢复命令 | 分别用 nft 和 legacy 后端做内核测试。只维护带标签的对端例外规则，不管理原生 nftables。 |
| 信任 | 每个集群独立的签名密钥和集群标识；传输时验证身份 | 两个独立的[单节点站点](https://github.com/memeloop-online/hybridscale/tree/v1.0.1/tests/isolation)验证接入、信任域不匹配、升级和离线运行。未测试跨站吞吐量。 |
| 诊断 | 某一时刻的本机观测，可补充接收端和策略证据 | 参见[路径诊断](diagnosis.md)。主机端不需要 cluster-admin 权限或 Headscale 凭据。 |

具体构建和实机覆盖范围以发布说明为准。新站点应先在每台主机上运行[审计](audit.md)。每次[交接规则写入权](source-preservation.md)前后，都要双向测试 TCP 和 UDP，核对接收端记录的源地址，并测试一条无关的外部连接。保留上一版二进制和写入权配置，以便恢复。

## v1.0.1 的 Alpine 实机验收结果

除 CI 冒烟测试外，[实机验收记录](https://github.com/memeloop-online/hybridscale/issues/16#issuecomment-8221419597)还覆盖了在 Alpine x86_64 上安装原始发布包、通过 mTLS 获取签名包、验签同步、确认计划为空、启动和停止 OpenRC 审计服务，以及交接写入权。支持 JSON 的 `ip` 由 `iproute2-minimal` 提供。14 条带标签的规则和单独管理的原生 nftables 出站策略均保持不变。

在八个混合版本节点之间，56 个方向分别通过 Pod IP、ClusterIP 和 Service DNS 进行 TCP、UDP 测试，交接后 336/336 次都保留了 Pod 源地址。交接前有一次 UDP 超时，在针对性复测和最终全量测试中均未重现。未测试冷重启或线速性能。

## 示例：east 审计通过，但 west 接收端的源地址与预期不符

在已安装[主机软件包](packaging.md)的 `east` 上运行：

```sh
bin=/opt/hybridscale-host/current/hybridscale
"$bin" boots --topology /etc/hybridscale/verified.json --node east --plan
"$bin" boots --topology /etc/hybridscale/verified.json --node east --diagnose west
```

在 `west` 上交换两个节点名再运行。即使计划中的 `report.findings` 为空且 `transaction: null`，仍应分别用 Pod IP 和 Service 建立新连接，在接收端比较源地址。如果只有 Service 路径改变了源地址，先检查 Service 转发和地址伪装，再决定是否修改对端规则。退出码为 3 时，先查看 `report.findings` 中级别为 `unknown` 的条目，重新执行失败的观测，再决定是否修改规则。

## 变更失败后的恢复步骤

* **刷新失败。** 保留最后一份已验签的本地存储。Boots 读取本地状态，不依赖发布端在线。检查时钟、证书链、签名密钥、集群标识、主机身份和清单。恢复分发后[同步新快照](delivery.md)。不要清除防重放历史。若怀疑信任链受损，暂停同步和 apply，先通过独立渠道重新建立信任，再接入主机。
* **升级失败。** 暂停调度，等单次检查结束。切到审计模式，检查 `current` 和 `previous`。若 `previous` 指向预期版本，从[安装包目录](packaging.md)运行 `sh packaging/install.sh revert`。核对可执行文件版本，运行审计并重复流量测试。通过后再恢复预定的写入者和调度。
* **连通性发生变化。** 使用独立的管理通道。将 `boots --plan` 与上次正常状态对比。必要时把带标签规则的写入权交还给原来的唯一写入者。[分别核查](route-lifecycle.md)路由通告、审批和访问授权。只回退受影响的前缀。停止服务或卸载软件包不会回退网络策略。
