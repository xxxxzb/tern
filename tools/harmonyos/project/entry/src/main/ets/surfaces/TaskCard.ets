const storage = new LocalStorage();

@Entry(storage)
@Component
struct TaskCard {
  @LocalStorageProp('connection') connection: string = 'unknown';
  @LocalStorageProp('attention') attention: string = '';
  @LocalStorageProp('running') running: string = '';
  @LocalStorageProp('finished') finished: string = '';
  @LocalStorageProp('updated') updated: string = '';

  @Builder
  metric(value: string, label: Resource) {
    Column({ space: 4 }) {
      Text(value).fontSize(26).fontWeight(FontWeight.Medium).fontColor($r('app.color.task_ink'))
        .maxLines(1).minFontSize(15).maxFontSize(26)
      Text(label).fontSize(13).fontColor($r('app.color.task_subtle')).maxLines(1)
    }.layoutWeight(1)
  }

  build() {
    Column() {
      Row({ space: 8 }) {
        Text($r('app.string.app_name')).fontWeight(FontWeight.Bold).fontSize(16).fontColor($r('app.color.task_ink'))
        if (this.connection === 'partial') {
          Text($r('app.string.tasks_partial')).fontSize(11).fontColor($r('app.color.task_subtle')).maxLines(1)
        }
        Blank()
        if (this.updated !== '') {
          Text($r('app.string.tasks_updated', this.updated)).fontSize(11).fontColor($r('app.color.task_subtle'))
            .maxLines(1).minFontSize(10).maxFontSize(11)
        }
      }.width('100%').height('21%')
      .onClick(() => {
        postCardAction(this, { action: 'router', abilityName: 'EntryAbility', params: { ternRoute: 'inbox' } });
      })
      Row() {
        if (this.connection === 'online' || this.connection === 'partial') {
          this.metric(this.attention, $r('app.string.tasks_attention'))
          this.metric(this.running, $r('app.string.tasks_running'))
          this.metric(this.finished, $r('app.string.tasks_finished'))
        } else {
          Text(this.connection === 'unpaired' ? $r('app.string.tasks_pair') :
            this.connection === 'offline' ? $r('app.string.tasks_offline') : $r('app.string.tasks_unknown'))
            .fontSize(15).maxLines(2).fontColor($r('app.color.task_subtle')).textAlign(TextAlign.Center)
        }
      }.width('100%').layoutWeight(1).justifyContent(FlexAlign.Center)
      .onClick(() => {
        postCardAction(this, { action: 'router', abilityName: 'EntryAbility', params: { ternRoute: 'inbox' } });
      })
      Divider().color($r('app.color.task_rule')).strokeWidth(1)
      Row() {
        Text($r('app.string.shortcut_agent')).fontSize(13).fontColor($r('app.color.task_ink')).maxLines(1)
          .layoutWeight(1).height('100%').textAlign(TextAlign.Center)
          .onClick(() => {
            postCardAction(this, { action: 'router', abilityName: 'EntryAbility', params: { ternRoute: 'agent' } });
          })
        Text($r('app.string.tasks_terminal')).fontSize(13).fontColor($r('app.color.task_ink')).maxLines(1)
          .layoutWeight(1).height('100%').textAlign(TextAlign.Center)
          .onClick(() => {
            postCardAction(this, { action: 'router', abilityName: 'EntryAbility', params: { ternRoute: 'terminal' } });
          })
        if (this.connection === 'unpaired') {
          Text($r('app.string.shortcut_scan')).fontSize(13).fontColor($r('app.color.task_ink')).maxLines(1)
            .layoutWeight(1).height('100%').textAlign(TextAlign.Center)
            .onClick(() => {
              postCardAction(this, { action: 'router', abilityName: 'EntryAbility', params: { ternRoute: 'scan' } });
            })
        } else {
          Text($r('app.string.tasks_approvals')).fontSize(13).fontColor($r('app.color.task_ink')).maxLines(1)
            .layoutWeight(1).height('100%').textAlign(TextAlign.Center)
            .onClick(() => {
              postCardAction(this, { action: 'router', abilityName: 'EntryAbility', params: { ternRoute: 'attention' } });
            })
        }
      }.width('100%').height('29%')
    }.width('100%').height('100%').padding({ top: 8, left: 14, right: 14, bottom: 4 })
    .backgroundColor($r('app.color.task_surface'))
  }
}
