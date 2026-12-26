import { accessibility } from '@kit.AccessibilityKit';
import { KeyboardAvoidMode } from '@kit.ArkUI';
import { dispatchKey } from '../keyboard';
import tern from 'libentry.so';

function onAccessibility(enabled: boolean): void {
  tern.accessibility(enabled);
}

@Entry
@Component
struct Index {
  aboutToAppear(): void {
    this.getUIContext().setKeyboardAvoidMode(KeyboardAvoidMode.NONE);
    accessibility.on('accessibilityStateChange', onAccessibility);
    onAccessibility(accessibility.isOpenAccessibilitySync());
  }

  aboutToDisappear(): void {
    accessibility.off('accessibilityStateChange', onAccessibility);
    onAccessibility(false);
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
      .onKeyEventDispatch(dispatchKey)
      .expandSafeArea([SafeAreaType.SYSTEM, SafeAreaType.CUTOUT])
  }
}
