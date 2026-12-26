import { Want } from '@kit.AbilityKit';
import { uniformTypeDescriptor as utd } from '@kit.ArkData';
import { fileIo } from '@kit.CoreFileKit';
import { hilog } from '@kit.PerformanceAnalysisKit';
import { systemShare } from '@kit.ShareKit';
import tern from 'libentry.so';
import { externalFile } from './share';

export class ShareReceiver {
  private reading: boolean = false;
  private stopped: boolean = false;

  stop(): void {
    this.stopped = true;
  }

  async receive(want: Want, bundle: string, failed: (message: Resource) => void): Promise<void> {
    if (this.reading) {
      failed($r('app.string.share_busy'));
      return;
    }
    this.reading = true;
    let file: fileIo.File | undefined;
    try {
      const records = (await systemShare.getSharedData(want)).getRecords();
      if (this.stopped) {
        return;
      }
      const record = records[0];
      if (records.length !== 1 || !record.uri || !externalFile(record.uri, bundle) ||
        (record.utd !== utd.UniformDataType.IMAGE &&
          !utd.getTypeDescriptor(record.utd).belongsTo(utd.UniformDataType.IMAGE))) {
        failed($r('app.string.share_invalid'));
        return;
      }
      file = await fileIo.open(record.uri, fileIo.OpenMode.READ_ONLY);
      if (!this.stopped && !tern.receive(file.fd)) {
        failed($r('app.string.share_busy'));
      }
    } catch (error) {
      hilog.warn(0, 'Tern', 'Cannot import shared image (%{public}d)', error.code);
      if (!this.stopped) {
        failed($r('app.string.share_invalid'));
      }
    } finally {
      this.reading = false;
      if (file) {
        try {
          await fileIo.close(file);
        } catch (error) {
          hilog.warn(0, 'Tern', 'Cannot close shared image (%{public}d)', error.code);
        }
      }
    }
  }
}
