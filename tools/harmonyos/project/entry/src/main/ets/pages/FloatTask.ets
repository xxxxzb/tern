@Entry({ useSharedStorage: true })
@Component
struct FloatTask {
  @LocalStorageProp('status') status: string = 'unknown';
  @LocalStorageProp('updated') updated: string = '';

  private label(): Resource {
    switch (this.status) {
      case 'running': return $r('app.string.tasks_running');
      case 'waiting': return $r('app.string.float_waiting');
      case 'failed': return $r('app.string.float_failed_task');
      case 'finished': return $r('app.string.tasks_finished');
      case 'idle': return $r('app.string.float_idle');
      default: return $r('app.string.float_unknown');
    }
  }

  build() {
    Column({ space: 6 }) {
      Text($r('app.string.float_current')).fontSize(13).fontColor($r('app.color.task_subtle')).maxLines(1)
      Text(this.label()).fontWeight(FontWeight.Medium).fontSize(22).fontColor($r('app.color.task_ink'))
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
