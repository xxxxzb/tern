import { taskLabel } from '../surfaces/TaskFloat';

@Entry({ useSharedStorage: true })
@Component
struct FloatTask {
  @LocalStorageProp('status') status: string = 'unknown';
  @LocalStorageProp('updated') updated: string = '';

  build() {
    Column({ space: 6 }) {
      Text($r('app.string.float_current')).fontSize(13).fontColor($r('app.color.task_subtle')).maxLines(1)
      Text(taskLabel(this.status)).fontWeight(FontWeight.Medium).fontSize(22).fontColor($r('app.color.task_ink'))
        .maxLines(2).minFontSize(15).maxFontSize(22).textAlign(TextAlign.Center)
      if (this.updated !== '' && this.status !== 'unknown') {
        Text(this.updated).fontSize(11).fontColor($r('app.color.task_subtle')).maxLines(1)
      }
    }.justifyContent(FlexAlign.Center).width('100%').height('100%').padding(12)
    .backgroundColor($r('app.color.task_surface'))
    .onClick(() => {
      const activate = this.getUIContext().getSharedLocalStorage()?.get<() => void>('activate');
      activate?.();
    })
  }
}
