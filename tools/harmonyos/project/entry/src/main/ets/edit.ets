import { ComponentContent, promptAction, UIContext } from '@kit.ArkUI';
import tern from 'libentry.so';
import { EditAction, EditRequest } from './editRequest';

export class EditMenu {
  readonly request: EditRequest;
  private controller: promptAction.DialogController = new promptAction.DialogController();
  private content?: ComponentContent<EditMenu>;

  constructor(args: string[]) {
    this.request = new EditRequest(args, (id: string, index: number) => tern.edit(id, index));
  }

  async open(ui: UIContext, bottomInset: number): Promise<void> {
    try {
      this.content = new ComponentContent<EditMenu>(ui, wrapBuilder(editActions), this);
      await ui.getPromptAction().openCustomDialogWithController(this.content, this.controller, {
        alignment: DialogAlignment.Bottom,
        offset: { dx: 0, dy: -ui.px2vp(bottomInset) },
        maskColor: Color.Transparent,
        onWillDisappear: () => { this.request.finish(); },
        onDidDisappear: () => { this.release(); }
      });
      if (!this.request.pending) {
        this.controller.close();
      }
    } catch {
      this.request.finish();
      this.release();
    }
  }

  private release(): void {
    this.content?.dispose();
    this.content = undefined;
  }

  close(action?: EditAction, authorized: boolean = false): void {
    if (this.request.finish(action, authorized)) {
      this.controller.close();
    }
  }
}

@Builder
function editActions(menu: EditMenu) {
  Column() {
    ForEach(menu.request.actions, (action: EditAction) => {
      if (action.paste) {
        PasteButton({ text: PasteDescription.PASTE, buttonType: ButtonType.Normal })
          .width('100%')
          .fontSize(16)
          .fontColor($r('sys.color.font_primary'))
          .backgroundColor($r('sys.color.background_primary'))
          .padding({ top: 14, bottom: 14 })
          .onClick((_event: ClickEvent, result: PasteButtonOnClickResult) => {
            menu.close(action, result === PasteButtonOnClickResult.SUCCESS);
          })
      } else {
        Button(action.label, { type: ButtonType.Normal })
          .width('100%')
          .fontSize(16)
          .fontColor($r('sys.color.font_primary'))
          .backgroundColor($r('sys.color.background_primary'))
          .padding({ top: 14, bottom: 14 })
          .onClick(() => menu.close(action))
      }
    }, (action: EditAction) => action.index.toString())
  }
  .width(240)
  .padding(8)
  .backgroundColor($r('sys.color.background_primary'))
  .borderRadius(16)
}
