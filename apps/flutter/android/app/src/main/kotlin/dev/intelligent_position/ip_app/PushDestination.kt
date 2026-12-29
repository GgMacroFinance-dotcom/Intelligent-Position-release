package dev.intelligent_position.ip_app

// 与 Dart 的 alertPayload 一致。节点离线通知只有标签，点开去总览。
internal fun pushDestination(node: String, thread: String, tag: String): String = when {
    node.isNotEmpty() -> "$node\n$thread"
    thread.isEmpty() && tag.startsWith("node:") && tag.endsWith(":offline") -> "*\n"
    else -> thread
}
