#!/bin/sh
# 检查出题的题目表：把每题写的两个根代回方程验算，再查分档和系数要求。
# 用法：sh check/questions.sh output/questions.csv
# 表的格式（UTF-8，逗号分隔，第一行是列名）：
#   id,level,a,b,c,root1,root2
#   level 只能是 基础、巩固、提升，各 3 题；方程是 a x² + b x + c = 0，a、b、c 是整数；
#   root1、root2 是两个不相等的根，写成整数或最简分数（如 -1/2）；
#   基础题 a = 1，提升题 a ≥ 2；九个方程不能重复。
# 全部通过退出码 0，否则逐条打印问题、退出码 1。只用 POSIX sh 和 awk。
set -u
file="${1:-output/questions.csv}"
if [ ! -f "$file" ]; then
  echo "没有 $file"
  exit 1
fi
awk -F, '
function trim(s) { gsub(/^[ \t\r"]+|[ \t\r"]+$/, "", s); return s }
function isint(s) { return s ~ /^-?[0-9]+$/ }
function isfrac(s) { return isint(s) || s ~ /^-?[0-9]+\/[0-9]+$/ }
function val(s,   p) {
  if (index(s, "/") == 0) return s + 0
  split(s, p, "/")
  return (p[1] + 0) / (p[2] + 0)
}
function absv(x) { return x < 0 ? -x : x }
function bad(msg) { print "第 " NR " 行：" msg; err++ }
NR == 1 {
  sub(/^\357\273\277/, "")
  head = ""
  for (i = 1; i <= NF; i++) head = head (i > 1 ? "," : "") trim($i)
  if (head != "id,level,a,b,c,root1,root2") { print "表头是 " head "，应为 id,level,a,b,c,root1,root2"; err++; exit }
  next
}
trim($0) == "" { next }
{
  rows++
  if (NF != 7) { bad("应有 7 个格子，实际 " NF " 个"); next }
  level = trim($2); a = trim($3); b = trim($4); c = trim($5); r1 = trim($6); r2 = trim($7)
  if (level != "基础" && level != "巩固" && level != "提升") { bad("level 是 " level "，只能是 基础、巩固、提升"); next }
  count[level]++
  if (!isint(a) || !isint(b) || !isint(c)) { bad("a、b、c 要是整数"); next }
  if (a + 0 == 0) { bad("a 不能是 0"); next }
  if (level == "基础" && a + 0 != 1) bad("基础题的 a 应为 1，实际 " a)
  if (level == "提升" && a + 0 < 2) bad("提升题的 a 应不小于 2，实际 " a)
  key = (a + 0) "," (b + 0) "," (c + 0)
  if (key in seen) bad("方程和第 " seen[key] " 行重复")
  seen[key] = NR
  if (!isfrac(r1) || !isfrac(r2)) { bad("根要写成整数或分数：" r1 "、" r2); next }
  x1 = val(r1); x2 = val(r2)
  if (absv(x1 - x2) < 1e-9) { bad("两个根相同：" r1 "、" r2); next }
  scale = absv(a) + absv(b) + absv(c)
  for (k = 1; k <= 2; k++) {
    x = (k == 1) ? x1 : x2
    r = (k == 1) ? r1 : r2
    lhs = a * x * x + b * x + c
    if (absv(lhs) > 1e-6 * scale) bad("x = " r " 代回 " a "x² + (" b ")x + (" c ") 得 " lhs "，不是 0")
  }
}
END {
  if (NR == 0) { print "表是空的"; exit 1 }
  if (rows != 9) { print "应有 9 题，实际 " rows + 0 " 题"; err++ }
  split("基础 巩固 提升", lv, " ")
  for (i = 1; i <= 3; i++) if (count[lv[i]] != 3) { print lv[i] "题应有 3 题，实际 " count[lv[i]] + 0 " 题"; err++ }
  if (err) exit 1
  print "9 题全部验算通过"
}
' "$file"
