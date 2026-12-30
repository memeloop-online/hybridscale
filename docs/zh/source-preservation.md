# 交接 IPv4 源地址保留规则

Boots 只管理一类规则：IPv4 `nat` 表内置 `POSTROUTING` 链中带 `k3s-pod-peer` 注释的例外规则。每台主机上的这条精确注释只供一个集群、一个写入程序使用。如果把 `RETURN` 放在自定义子链中，报文返回父链后仍会继续匹配规则，源地址仍可能被改写。

同一个方向的连接在两台主机上匹配相同的源网段和目的网段。区别在于出口接口：发送端为 `tailscale0`，接收端为 `cni0`。反向新建连接时，源网段与目的网段对调。带地址伪装标记的 Service 流量仍由 kube-proxy 处理。现有出口规则仍由原管理程序负责。Boots 不修改 Tailscale 偏好设置、授权、路由或 CNI 设置。

## 先在一对主机上启用

1. 安装经过审查的可执行文件，将完整的 Hat 快照复制到归 root 所有的目录。保留上一份快照和服务配置。更新时，先验证新文件，再在同一文件系统内通过重命名替换旧文件。无法获取清单或传输中断时，保留本地文件。
2. 审计两台主机。确认双向路由都已获批，访问策略允许预期连接。在测试 Pod 之间双向新建连接，记录接收端套接字返回的对端地址。另外还要检查对一个 Service 和一个外部目标的访问。
3. 在每台主机上预览变更，将 `east` 换成该主机在清单中的名称：

   ```sh
   hybridscale boots --node east --topology /etc/hybridscale/topology.json --plan
   ```

   只有报告没有发现问题且 `transaction` 为 `null` 时，才表示无需修复。即使只是预览，发现配置漂移也会返回退出码 2。路由或身份检查发现问题，或观测不完整时，都不会生成事务。此时请查看[审计报告](audit.md)。
4. 停止原程序对带标记规则的写入，保留其余任务。每次只在一台主机上应用变更：

   ```sh
   hybridscale boots --node east --topology /etc/hybridscale/topology.json --apply
   ```

   Boots 用 `/run/hybridscale.lock` 防止自身多个实例并发写入。它将精确匹配的删除和插入操作作为一个事务提交给 `iptables-restore --wait 5 --noflush`，随后回读结果。提交失败会报错；回读失败时应重新检查，不要恢复整张表。

   内置链的默认策略必须为 `ACCEPT`。`iptables` 和 `iptables-restore` 必须使用相同的后端。遇到不支持的规则或需要移除对端时，请与当前管理方协调处理：带标签的规则不在批准的规则集内时，修复会中止。修复只重建受管规则集，并重置这些规则的计数器。状态符合预期时不会写入。
5. 再次预览并复测流量。定期执行时，可以用主机定时器运行相同命令。为调用本地工具的服务设置超时，并确保管理连接不依赖 Kubernetes。

## east 上的规则顺序

在 `east` 上运行 `iptables -w 5 -t nat -S POSTROUTING`。下例中，与 `west` 通信的两条例外规则排在已有的出口规则之前：

```text
-P POSTROUTING ACCEPT
-A POSTROUTING -s 10.32.1.0/24 -d 10.32.2.0/24 -o tailscale0 -m mark ! --mark 0x4000/0x4000 -m comment --comment k3s-pod-peer -j RETURN
-A POSTROUTING -s 10.32.2.0/24 -d 10.32.1.0/24 -o cni0 -m mark ! --mark 0x4000/0x4000 -m comment --comment k3s-pod-peer -j RETURN
-A POSTROUTING -s 10.32.0.0/16 -o tailscale0 -j MASQUERADE
```

从 `10.32.1.7` 发往 `10.32.2.8` 的报文如果未设置 `0x4000` 标记位，就会命中第一条 `RETURN`，结束当前链的处理，源地址不会被后面的 `MASQUERADE` 改写。若把这条 `MASQUERADE` 移到第一条 `RETURN` 前，审计会报告 `late (after MASQUERADE)`。第二条 `RETURN` 匹配来自 `west`、经 `cni0` 发出的流量。在 `west` 上，两个 /24 网段的位置互换。

只有可能匹配同一流量的 `MASQUERADE` 规则才需要排在对应的 `RETURN` 之后。仅匹配 `-m mark --mark 0x4000/0x4000` 的规则可以排在两条例外之前，因为两条 `RETURN` 都排除了这类报文。Boots 只管理带标签的例外规则，不管理 `MASQUERADE`。

## 示例：缺少一条隧道出口例外规则

仅缺少第一条 `RETURN` 时，`east` 上的预览结果 `report.findings` 包含以下条目：

```json
{
  "level": "drift",
  "check": "nat",
  "message": "missing k3s-pod-peer RETURN from 10.32.1.0/24 to 10.32.2.0/24 via tailscale0"
}
```

`transaction` 先删除已有的网桥例外，再依次插入网桥规则和隧道规则。两次都插入到第 1 位，因此最终隧道规则排在最前面。确认接口名称和管理权归属后再执行第 4 步。修复后重新预览，预期结果如下：

```json
{"report": {"node": "east", "peers": 1, "findings": []}, "transaction": null}
```

从 Pod `10.32.1.7` 向 Pod `10.32.2.8` 新建直连时，接收端的对端地址应为 `10.32.1.7`。若结果不符，请[记录预期和实际源地址以便诊断](diagnosis.md)。

## 交还管理权

停止 Boots 的写入任务，等待正在执行的实例结束。恢复原管理程序的快照和配置，启动其状态协调任务，再次审计并用新连接验证流量。交接期间保留生效中的规则。替换整张 NAT 表会丢失其他网络组件在此期间做出的变更。
