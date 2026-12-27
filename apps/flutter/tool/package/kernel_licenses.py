#!/usr/bin/env python3
"""把编进内核的每个 Rust 依赖的许可声明收成一个文件，随安装包带上（MIT、BSD、Apache-2.0 都要求）。
团队上下文系统（TCMS）是内核的 git 依赖，也在里面。App 自己的依赖由 Flutter 收在 flutter_assets/NOTICES.Z。

    kernel_licenses.py <目标平台，如 x86_64-unknown-linux-gnu> <输出文件>
"""

import json
import subprocess
import sys
from pathlib import Path

NAMES = ("LICENSE", "LICENCE", "COPYING", "COPYRIGHT", "NOTICE")
RUST = Path(__file__).resolve().parents[4] / "rust"


def linked_packages(target):
    """从 ip-cli 出发，只走编进程序的普通依赖：不算测试用的、构建脚本用的和过程宏。"""
    metadata = json.loads(
        subprocess.run(
            ["cargo", "metadata", "--locked", "--format-version", "1", "--filter-platform", target],
            cwd=RUST, check=True, stdout=subprocess.PIPE, encoding="utf-8",
        ).stdout
    )
    packages = {p["id"]: p for p in metadata["packages"]}
    nodes = {n["id"]: n for n in metadata["resolve"]["nodes"]}
    todo = [i for i, p in packages.items() if p["name"] == "ip-cli"]
    seen = set(todo)
    while todo:
        for dep in nodes[todo.pop()]["deps"]:
            normal = any(k["kind"] is None for k in dep["dep_kinds"])
            macro = any("proc-macro" in t["kind"] for t in packages[dep["pkg"]]["targets"])
            if normal and not macro and dep["pkg"] not in seen:
                seen.add(dep["pkg"])
                todo.append(dep["pkg"])
    # 没有 source 的是这个仓库自己的 crate，许可是安装包里的 LICENSE。
    return sorted((packages[i] for i in seen if packages[i]["source"]), key=lambda p: (p["name"], p["version"]))


def license_files(package):
    folder = Path(package["manifest_path"]).parent
    # git 依赖的许可常常只在仓库根目录（比如 TCMS），往上找到那次检出的根为止。
    folders = [folder]
    if package["source"].startswith("git+"):
        while not (folders[-1] / ".git").exists() and folders[-1] != folders[-1].parent:
            folders.append(folders[-1].parent)
    for place in folders:
        found = [f for f in place.iterdir() if f.is_file() and f.name.upper().startswith(NAMES)]
        if found:
            return sorted(found)
    return []


def main():
    target, out = sys.argv[1:]
    # 同一份正文（多半是 Apache-2.0）只印一次，各个包写编号。
    texts, entries, missing = {}, [], []
    packages = linked_packages(target)
    for package in packages:
        numbers = []
        for file in license_files(package):
            text = file.read_text(encoding="utf-8", errors="replace").strip()
            numbers.append(texts.setdefault(text, len(texts) + 1))
        if numbers:
            where = "正文 / text: " + ", ".join(f"[{n}]" for n in numbers)
        else:
            missing.append(package["name"])
            where = "包里没有正文 / no text in the package; authors: " + (", ".join(package["authors"]) or "-")
        entries.append(f"{package['name']} {package['version']}\n  {package['license']}\n  {package['repository'] or '-'}\n  {where}")
    head = "内核 ip 用到的开源软件 / Open source software in the ip kernel"
    bodies = [f"[{number}]\n\n{text}" for text, number in texts.items()]
    line = "\n\n" + "=" * 80 + "\n\n"
    Path(out).write_text(line.join([head, "\n\n".join(entries), *bodies]) + "\n", encoding="utf-8")
    print(f"{len(packages)} 个依赖、{len(texts)} 份许可正文写进 {out}；没有正文的 {len(missing)} 个：{', '.join(missing)}")


if __name__ == "__main__":
    main()
