# 通告 Pod 子网

子网路由节点可以在控制平面批准前通告前缀。同一前缀即使只选中一个路由节点，其他获批节点的授权也仍然有效。实际转发情况需要在选中的路径上单独验证。

## 在通告主机上操作

使用可信的 Hat 快照和本机节点名预览通告。预览不会修改守护进程的设置：

```sh
hybridscale routes --topology topology.json --node east
```

确认 `node` 和 `prefix` 对应要通告的主机和 Pod 子网。如果 `desired` 为 `true` 且 `advertised` 为 `false`，再将该前缀加入通告列表：

```sh
hybridscale routes --topology topology.json --node east --apply
```

`previously_advertised` 表示首次读取时是否已通告，`desired` 表示期望状态，`advertised` 表示实际观察到的结果。只有写入并验证成功，`changed` 才为 `true`。即使期望通告的路由尚不存在，预览成功也会返回退出码 0。命令不要求已能路由到对端，也不需要访问 Kubernetes。

命令会核对 Tailscale 身份，通过本地守护进程的 Unix 套接字读取状态和访问偏好设置。主机需要安装 `tailscale` 和支持 Unix 套接字的 `curl`，执行用户也需要有权访问该套接字。非默认安装可用 `--socket` 指定路径。套接字所在目录应由运维人员控制。

每个守护进程的通告列表只能由一个程序负责写入。LocalAPI 可以让无关的偏好设置保持不变，但不能以原子操作单独添加一个前缀。Hybridscale 会保留其他 IPv4 和 IPv6 条目，包括默认路由。它在套接字所在目录加锁，协调遵守该锁的写入程序，在变更前重新读取当前列表，并在写入后验证结果。其他不遵守该锁的程序仍可能并发修改列表。若操作超时或验证失败，请重新预览，确认实际状态。

如果应用连接器（App Connector）正在运行，更新列表还会清除 tailscaled 学到的路由。此时 Hybridscale 允许预览，但拒绝写入。

## 从另一台主机观察

在控制平面批准该子网的精确前缀，或使用现有的自动审批机制。不要将审批凭据放在通告主机上。直接查看控制平面的批准记录，不要根据当前通告反推授权。然后在 `west` 上运行：

```sh
hybridscale routes --topology topology.json --node west --observe east
hybridscale boots --topology topology.json --node west
```

如果该精确前缀的主路由指向预期对端，`selected` 为 `true`；如果归属冲突，则为 `false`；如果无法确认选路，则为 `null`。这个字段不反映报文是否送达。还需分别检查内核转发和新建的应用连接。

## 示例：已通告，但对端尚无法确认选路

本例中，`east` 的 Pod CIDR 为 `10.32.1.0/24`，尚未通告。首次预览返回：

```json
{
  "node": "east", "prefix": "10.32.1.0/24",
  "previously_advertised": false, "desired": true,
  "changed": false, "advertised": false
}
```

这次预览没有写入任何内容。首次通告并验证成功后，`changed` 和 `advertised` 都会变为 `true`。此时在 `west` 上运行带 `--observe east` 的命令，仍可能得到：

```json
{"observer": "west", "peer": "east", "prefix": "10.32.1.0/24", "selected": null}
```

`selected: null` 表示选路结果未知，不代表审批被拒绝。请核对控制平面对 `east` 通告该精确前缀的审批记录和 `west` 上的可见路由，然后再次观察。等 `selected` 为 `true` 后，[在 `west` 上审计转发状态](audit.md)，再向 `east` 上的 Pod 发起新连接。

## 显式撤回通告

先排空流量，停止这台主机上定时通告路由的任务。使用明确授权本机该前缀的快照，不要靠删减对端列表来撤回通告。先预览从 `east` 撤回 `10.32.1.0/24` 的操作，预览不会修改通告列表：

```sh
hybridscale routes --topology topology.json --node east --withdraw 10.32.1.0/24
```

确认 `node` 为 `east`，`prefix` 为 `10.32.1.0/24`。如果 `desired` 为 `false` 且 `advertised` 为 `true`，再从通告列表中移除该前缀：

```sh
hybridscale routes --topology topology.json --node east --withdraw 10.32.1.0/24 --apply
```

即使该通告在引入 Hybridscale 之前就已存在，也会被撤回。请从另一台主机验证选路。另行撤销控制平面上对应的授权，保留其他授权。该命令不会修改防火墙规则。
