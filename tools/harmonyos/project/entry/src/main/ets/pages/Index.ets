import { KeyboardAvoidMode } from '@kit.ArkUI';
import tern from 'libentry.so';

@Entry
@Component
struct Index {
  aboutToAppear(): void {
    this.getUIContext().setKeyboardAvoidMode(KeyboardAvoidMode.NONE);
  }

  onBackPress(): boolean {
    return tern.back();
  }

  build() {
    Stack() {
      XComponent({ id: 'tern', type: XComponentType.SURFACE, libraryname: 'entry' })
        .width('100%')
        .height('100%')
        .focusable(true)
        .defaultFocus(true)
    }
      .width('100%')
      .height('100%')
      .expandSafeArea([SafeAreaType.SYSTEM, SafeAreaType.CUTOUT])
  }
}
