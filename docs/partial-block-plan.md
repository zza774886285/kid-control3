# 部分封禁方案（只断小红书 + 3 个游戏）

> 状态：方案待确认，未改代码、未动 ROS。
> 目标：时间到/超限时只断 **小红书、蛋仔派对、超自然、米加小镇**，微信/学习/其它 App 照常。

---

## 1. 现状

封禁是"封设备"：

- IPv4：设备 IP 加进 ROS `block-tablet` 地址列表 → `chain=family action=reject src-address-list=block-tablet`（`*96`）
- IPv6：按 MAC 匹配的两条 reject 规则（`*24` 华为平板 / `*25` 张丽莎平板），改 `disabled` 开关

一条规则就断掉该设备全部流量，没有目标维度。

## 2. 改后

新增一个"目标 IP 列表" `kid-target`，规则只拦 `被封设备 → kid-target 里的 IP`：

```
chain=family action=reject src-address-list=block-tablet-partial dst-address-list=kid-target
```

设备 IP 进 `block-tablet-partial` 而不是 `block-tablet`，于是只断目标、其它放行。

**目标 IP 从哪来**：DPI 库 `access_log.remote` 字段，存的就是设备实际连的远端 IP（不是域名）。实测 7 天数据：

| App | 连接数 | 远端 IP 数 | 流量 |
|-----|-------|-----------|------|
| xiaohongshu | 3000 | 339 | 5.3 GB |
| game_preternatural | 528 | 66 | 740 MB |
| game_egg | 28 | 7 | 13 MB |
| game_miga | 29 | 11 | 0.3 MB |

因为封的是设备真实连过的 IP，**HTTPDNS 绕过也挡得住**（DPI 记的是实际 IP，不是解析结果）。

## 3. ROS 改动（Winbox 手动执行）

```routeros
# 1. 新增部分封禁规则（追加到 family 链末尾，不影响现有两条）
/ip firewall filter add chain=family action=reject src-address-list=block-tablet-partial dst-address-list=kid-target comment="kid-control3 partial"

# 2. 验证
/ip firewall filter print where chain=family
```

地址列表 `kid-target` / `block-tablet-partial` 不用预建，kc3 写入时自动出现。

回滚（一条不剩地还原）：

```routeros
/ip firewall filter remove [find where comment="kid-control3 partial"]
/ip firewall address-list remove [find where list=kid-target]
/ip firewall address-list remove [find where list=block-tablet-partial]
```

## 4. kc3 改动

### 4.1 新增 `src/ros/target_list.rs`

```rust
/// 从 DPI 拉目标 App 的远端 IPv4，同步到 ROS address-list
pub async fn sync_target_ips(
    dpi_url: &str,        // DPI_MYSQL_URL
    ros: &RosClient,
    apps: &[String],      // ["xiaohongshu","game_egg","game_preternatural","game_miga"]
    list: &str,           // "kid-target"
    window_sec: i64,      // 86400
) -> anyhow::Result<usize>
```

流程：
1. MySQL：`SELECT DISTINCT remote FROM access_log WHERE ts_start > now-window AND app IN (...) AND remote REGEXP '^([0-9]{1,3}\.){3}[0-9]{1,3}$'`
2. 过滤私网段（10./192.168./172.16-31.）
3. 读 ROS `/ip/firewall/address-list?list=kid-target`
4. 差量：缺的 `PUT` 新增，多出来的 `DELETE`（只删 `comment=kid-control3` 的条目，不动手工加的）

### 4.2 `src/config.rs`

```rust
pub fn block_mode(&self) -> String          // "full" | "partial"，默认 full
pub fn partial_apps(&self) -> Vec<String>   // 默认 xiaohongshu,game_egg,game_preternatural,game_miga
```

### 4.3 `src/scheduler/collect.rs`

`block()` 增加 `mode` 参数：

- `full` → 列表名用 `block-tablet`（现状不变）
- `partial` → 列表名用 `block-tablet-partial`，且封禁前先调 `sync_target_ips`

`unblock()` 两个列表都要清（防止切模式后残留）。

### 4.4 `src/main.rs`

管控循环（30s）里：只要有设备处于 partial 封禁，就顺带刷新一次 `kid-target`（追 CDN 换 IP）。

### 4.5 前端

设置页加一个下拉：`封禁方式 = 全部断网 / 只断指定 App`。默认"全部断网"，保持现有行为。

## 5. 风险与限制

1. **IPv6 第一期不做部分断**：现有 v6 封禁是整条 MAC 规则，带不了目标条件。部分模式下 v6 规则保持 `disabled=true`（放行）。风险是孩子若走 v6 访问小红书会绕过。实测 DPI 里小红书 24h 只有 11 行 v6，占比极低；先观察，需要时第二期再加 v6 目标规则。
2. **CDN 换 IP 有窗口**：封禁期间每 30~60 秒刷新目标 IP，最坏有约 1 分钟窗口能连上新 IP。
3. **DPI 落库延迟**：`access_log` 等连接结束才写库，长连接（游戏）进行中查不到当前 IP。所以刚封的瞬间靠历史 24h 的 IP 兜底，通常已覆盖。
4. **误伤**：`anticheatexpert.com` 是腾讯 ACE 反作弊，如果孩子以后玩其它腾讯游戏会被一起断。只玩超自然则无影响。
5. **列表规模**：24h 窗口约 100~200 条 IP，ROS CHR 无压力。

## 6. 验证步骤

1. ROS 加规则后，手工把一台平板 IP 加进 `block-tablet-partial`，`kid-target` 临时放 `113.207.53.2`（蛋仔服务器）
2. 平板打开小红书 → 应该打不开；打开微信 → 应该正常
3. 看 ROS `/ip firewall filter print stats where comment="kid-control3 partial"` 命中数在涨
4. 清掉测试条目

## 7. 工作量

- ROS：2 分钟（用户 Winbox 执行）
- kc3：约 250 行（新增 1 模块 + 3 处修改 + 前端 1 个下拉）
- 不动 atomdns、不动 DPI、不动 mihomo

## 8. 分期建议

- **第一期**：IPv4 部分封禁 + 前端开关，实测效果
- **第二期**（视情况）：IPv6 部分封禁、目标 IP 按 App 分组（现在是一个共享列表，不能只断小红书不断游戏）
