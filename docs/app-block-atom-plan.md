# App 级封禁方案（atom DNS 屏蔽 + ROS 整机断切换）

> 状态：方案已定，未实施。等用户叫的时候再动手。
> 2026-11-27 讨论定稿。取代 `partial-block-plan.md` 的按 IP 封禁思路（该思路已被实测证伪，见第 6 节）。

---

## 1. 目标

到点/超限时，只断**指定 App**（首选小红书、蛋仔、超自然），微信/学习照常。
且要求"到点立刻断"，不能让孩子把这局打完。

## 2. 三段式执行（核心）

| 步骤 | 落点 | 动作 |
|------|------|------|
| 1 | ROS | 设备 IP 进 `block-tablet`，`family` 链 reject 整机 → 游戏秒掉线 |
| 2 | ROS | 清该设备连接：`/ip firewall connection remove [find where src-address=10.1.1.98]` |
| 3 | atom(142) | 10~30 秒后撤掉整机 reject，改为 atom 客户端规则屏蔽目标域名 |

为什么必须先整机断一次：tls-host / DNS 屏蔽都只影响**新建连接**。
已建立的游戏连接会被 `forward #3 accept established,related,untracked` 放行。
整机 reject + 清连接把旧会话踢掉，游戏重连时才会撞上第 3 步的拦截。

## 3. atom 侧规则怎么建

- **人在面板建一次**：client 条件（设备 IP）+ 域名集 + `action: block`
- **kc3 只调 `PUT` 改 `enabled`**，永不修改 `match` / `action`
- 好处：不涉及 revision 冲突、不用同步 140、域名集更新不影响 kc3

atom API（142 上实测）：

```
GET    /api/v1/atom/rules            # 列表，含 version
POST   /api/v1/atom/rules            # 新增 → 201
PUT    /api/v1/atom/rules/{id}       # 修改（含 enabled）
DELETE /api/v1/atom/rules/{id}       # 删除 → 200
POST   /api/v1/atom/rules/dryrun     # 决策链预演，支持 client 参数
```

规则 JSON 结构：

```json
{"id":"r-xxx","enabled":true,"remark":"少儿屏蔽",
 "match":{"suffix":["xhscdn.com"],"client":["10.1.1.98"]},
 "action":{"type":"block"}}
```

> `match` 里客户端条件的确切字段名尚未确认（现有 11 条规则都没用到 client 条件），
> 落地前需先用一条临时规则试出来再删。

## 4. 解封延迟：不慢

实测结论：

- block 命中在 `rules` 步骤即终止，`caches: None` → **空应答不进 atom 缓存池**，关掉规则下次查询立刻正常
- 应答是 `NOERROR` + 0 答案 + **无 SOA**，没有 SOA 就没有负缓存 TTL，iOS/Android 系统解析器基本不缓存
- 唯一变量：App 进程内自建 DNS 缓存，可能几十秒~几分钟，与 atom 无关
- 应急清缓存：平板切一次飞行模式或重连 WiFi

## 5. kc3 改动（约 60~100 行）

- 新增 `src/atom.rs`：读规则 enabled / 写 enabled / 探活
- `config.yaml` 加 `app_block_backend = "atom" | "ros"`
- 封禁/解封入口加分支，调度与计时逻辑不动
- 前端加后端下拉

**以后回退 LocalDNS**：写个 mosdns 实现或切回 `ros`，业务逻辑不用改。

## 6. 实测数据（推翻的老结论，别再重复踩）

设备：10.1.1.98（MAC 80:5F:C5:31:4D:5E），30 天 DPI 数据。

**小红书端口分布（总 1966 MB）**

| 端口 | 流量 | tls-host 能否匹配 |
|------|------|------------------|
| TCP 443 | 983 MB | 能（但只第一次握手） |
| TCP 80 | 901 MB（44%） | **不能**，明文无 SNI |
| UDP 443 | 19 MB | 不能，QUIC 无 SNI |

图片视频 CDN（`fe-static.xhscdn.com`、`sns-video-v2.xhscdn.com`、`sns-note-i6.xhscdn.com`）全走 **80 端口**。
所以纯 tls-host 方案对小红书只有约 48% 效果，且表现为"图片能出、列表报错"的中间态。

**游戏**

- `game_preternatural` 30 天 924 条连接分布在 **154 个 IP** → 按 IP 封不可维护
- 超自然 TCP 80 还有 132 MB 资源流量，tls-host 管不到
- 该设备 30 天 UDP 记录里**没有任何游戏流量**（全是 pcdn_p2p/apple/douyin/quic），对战 UDP 在 DPI 里不可见

**IPv6**

- 小红书 14 天 1118 条连接，307 条走 v6（27%）；抖音类 64%
- 用户决策：直接关这两台平板的 IPv6 走 v4，不写 v6 规则
- 关 v6 的干净做法在 atomdns（有 `block_aaaa` 阶段）；ROS 的 ND 是 `interface=all`，无法按设备发 RA

## 7. 已知限制

1. **只改 142**：VIP 切到 140（mosdns+mihomo 旧栈）时 atom 规则不存在，App 级封禁失效，只剩 ROS 整机断。建议 kc3 加 atom 探活，失败就退回整机断。
2. atom 面板 `:80` 无密码，局域网任何人可改。
3. 域名清单里的 `*netease.com` 封的是网易游戏/CDN，不波及网易云音乐（163.com）。
4. `ppm.cn`（凤凰出版期刊）、`dizgslb.com`（混合 CDN）属 DPI 误归，建议剔除。
5. 游戏 UDP 对战无可靠手段，只能整机 drop（会误伤微信语音）。

## 8. 待验证（落地前）

- [ ] atom `match` 里 client 条件字段名
- [ ] `PUT` 是否可以只传 `enabled` 做部分更新
- [ ] 真机测解封后 App 多久恢复
- [ ] block 实际应答类型（SOA/0.0.0.0 配置在 `config_custom.yaml` 的屏蔽类型开关）
