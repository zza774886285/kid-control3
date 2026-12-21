/**
 * 设备类型判定：区分「华为平板」与「iPad」两套配色。
 *
 * 坑：config 里的设备名就是孩子的名字（"周楷依"/"周芓翕"），
 * 完全没有"华为"字样，所以早期用 name.includes("华为") 判断会让两台设备
 * 都落到 iPad 分支、显示同一个颜色。改按 MAC 判断。
 *
 * 新增设备时：把 MAC 加进对应列表，或让设备名带上型号。
 */
const HUAWEI_MACS = new Set([
  "A0:DE:0F:45:2D:39", // 周芓翕 · 华为平板
]);

// 华为常见 OUI 前缀（覆盖后续换机/加设备的情况）
const HUAWEI_OUI = ["A0:DE:0F", "48:7A:DA", "B0:5B:67", "8C:34:FD"];

export function isHuawei(mac: string | undefined, name: string | undefined): boolean {
  const m = (mac || "").toUpperCase();
  if (HUAWEI_MACS.has(m)) return true;
  if ((name || "").includes("华为")) return true;
  return HUAWEI_OUI.some((p) => m.startsWith(p));
}