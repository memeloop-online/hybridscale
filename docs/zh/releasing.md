# 发布 Hybridscale

提交拉取请求或推送到 `main` 时，CI 都会检查格式、运行 Clippy 和测试。两种情况下都会为 `x86_64-unknown-linux-musl` 构建 Linux amd64 压缩包，检查静态链接，并在干净的 Alpine 和 Ubuntu 镜像中以非 root 用户运行包内二进制的 `--version` 和离线 `hat` 命令。只有推送到 `main` 触发的 CI 才会上传压缩包和 SHA-256 校验文件。发布工作流使用 GitHub 内置令牌原样发布这两个文件，不重新构建二进制，也不向主机部署。

## 打标签前检查候选包

例如，[v1.0.1](https://github.com/memeloop-online/hybridscale/releases/tag/v1.0.1) 来自编号为 `52751522608` 的 CI 运行。要在新目录中检查候选包，请把下面的运行 ID 和版本换成目标值。核对的是压缩包的校验和，不是解压后的可执行文件的校验和。

```sh
set -eu
export GH_REPO=memeloop-online/hybridscale
run_id=52751522608
name=hybridscale-v1.0.1-linux-amd64
attempt=$(gh run view "$run_id" --json attempt --jq .attempt)
gh run download "$run_id" --name "$name-$attempt" --dir candidate
(cd candidate && sha256sum -c "$name.tar.gz.sha256")
```

预期输出 `hybridscale-v1.0.1-linux-amd64.tar.gz: OK`。如果历史构建产物已过期，仍可检查正式发布的附件，但不能用这些附件发起新的发布。校验不一致时立即停止。CI 冒烟测试会核对版本输出 `hybridscale 1.0.1`，并确认在 `east` 和 `west` 两个模拟节点的 Hat 输出中能找到 `west` 的 Pod 网段 `10.32.2.0/24`。请将[实机验收结果及其限制](support.md)与 CI 结果分开记录。

## 正式发布新版本

1. 合并已审核的版本号和锁文件变更。软件包版本为 `0.1.0` 时，GitHub 里程碑的标题必须恰好是 `v0.1.0`。更换版本时两者一起调整。
2. 选择该版本由推送到 `main` 触发且成功完成的 CI 运行。使用 **`databaseId`** 作为运行 ID，不要用运行序号。

   ```sh
   gh run list --workflow ci.yml --branch main --event push --status success \
     --json databaseId,headSha,displayTitle
   ```

3. 按路线图中的验收标准测试这份压缩包，在跟踪议题中记录脱敏后的证据并关闭里程碑。用英文准备发布说明，包含 CI 运行信息、压缩包 SHA-256、测试覆盖范围和限制。
4. 在仓库中为该次运行对应的确切提交打标签，并在 `main` 上触发发布工作流。如果附注标签已经发布，跳过创建和推送标签的命令。

   ```sh
   tag=v0.1.0
   run_id=123456789 # 换成选定的 databaseId
   sha=$(gh run view "$run_id" --json headSha --jq .headSha)
   git fetch origin main
   git tag -a "$tag" "$sha" -F /path/to/release-notes.md
   git push origin "refs/tags/$tag"
   gh workflow run release.yml --ref main -f run_id="$run_id" -f tag="$tag"
   ```

先检查 **Actions → Promote release**，再查看 **Releases**。工作流要求附注标签指向成功通过 CI 的提交，且里程碑已关闭。它按软件包版本和该次运行的尝试序号选择构建产物，验证校验和，然后原样发布 `.tar.gz` 和 `.tar.gz.sha256`。如果构建产物已过期，打标签前应对新的候选包重新验收。不要移动已发布的标签，也不要上传本地替代包。
