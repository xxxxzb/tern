import { common } from '@kit.AbilityKit';
import { deviceInfo } from '@kit.BasicServicesKit';
import { fileIo, picker } from '@kit.CoreFileKit';
import { photoAccessHelper } from '@kit.MediaLibraryKit';
import { hilog } from '@kit.PerformanceAnalysisKit';
import tern from 'libentry.so';

async function select(context: common.UIAbilityContext, args: string[]): Promise<string[]> {
  const limit = args[2] === '100' ? 100 : 1;
  try {
    if (args[1] === 'photos') {
      const options = new photoAccessHelper.PhotoSelectOptions();
      options.MIMEType = photoAccessHelper.PhotoViewMIMETypes.IMAGE_TYPE;
      options.maxSelectNumber = limit;
      options.isPhotoTakingSupported = true;
      if (deviceInfo.sdkApiVersion >= 26) {
        options.preferredCompatibleMode = photoAccessHelper.PreferredCompatibleMode.COMPATIBLE;
      }
      const result = await new photoAccessHelper.PhotoViewPicker().select(options);
      return result.photoUris;
    }
    const options = new picker.DocumentSelectOptions();
    options.maxSelectNumber = limit;
    if (args[3]) {
      options.fileSuffixFilters = [args[3]];
    }
    return await new picker.DocumentViewPicker(context).select(options);
  } catch (error) {
    hilog.warn(0, 'Picker', 'Selection failed (%{public}d)', error.code);
    return [];
  }
}

export async function pick(context: common.UIAbilityContext, args: string[]): Promise<void> {
  const files: fileIo.File[] = [];
  const names: string[] = [];
  const fds: number[] = [];
  const uris = await select(context, args);
  try {
    for (const uri of uris) {
      try {
        const file = await fileIo.open(uri, fileIo.OpenMode.READ_ONLY);
        files.push(file);
        const fd = file.fd;
        names.push(file.name);
        fds.push(fd);
      } catch (error) {
        hilog.warn(0, 'Picker', 'Cannot open selection (%{public}d)', error.code);
      }
    }
    tern.picked(args[0], names, fds);
  } finally {
    for (const file of files) {
      try {
        await fileIo.close(file);
      } catch (error) {
        hilog.warn(0, 'Picker', 'Cannot close selection (%{public}d)', error.code);
      }
    }
  }
}
