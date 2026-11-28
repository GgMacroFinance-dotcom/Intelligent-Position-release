// 聊天附件（m2-spec D-51，backlog F-23 ⑥）：选文件、上传前的检查、输入框里待发的附件。
// 选到就上传，发消息时带上主机给的 id；主机按内容认类型，图片交给能看图的模型，文字附件写进消息。

import 'package:file_selector/file_selector.dart';
import 'package:flutter/foundation.dart';

import 'protocol/models.dart';

/// 一个附件最大多少字节，和主机一样（m2-spec D-51）。
const maxAttachmentBytes = 8 * 1024 * 1024;

/// 一条消息最多带几个附件，和主机一样。
const maxAttachmentsPerMessage = 8;

/// 选到的一个文件。
@immutable
class PickedFile {
  const PickedFile(this.name, this.bytes);

  final String name;
  final Uint8List bytes;
}

/// 选文件：默认弹系统的选文件框，测试里换掉。
typedef FilePicker = Future<List<PickedFile>> Function();

/// 系统的选文件框，可以多选。取消时是空的。
Future<List<PickedFile>> pickFilesWithSystemDialog() async {
  final files = await openFiles();
  return [for (final f in files) PickedFile(f.name, await f.readAsBytes())];
}

/// 输入框里待发的一个附件：在传、传好了，或者没传上去（附上原因）。
class DraftAttachment {
  DraftAttachment(this.name, this.bytes);

  final String name;
  final int bytes;

  /// 主机回的说明；传好之前为空。
  Attachment? uploaded;

  /// 没传上去的原因。
  String? error;

  bool get uploading => uploaded == null && error == null;
}
