import { AbilityConstant, Configuration, Want, ConfigurationConstant, UIAbility } from '@kit.AbilityKit';
import { promptAction, window } from '@kit.ArkUI';
import { i18n } from '@kit.LocalizationKit';
import { connection } from '@kit.NetworkKit';
import { hilog } from '@kit.PerformanceAnalysisKit';
import { scanBarcode, scanCore } from '@kit.ScanKit';
import { haptic } from '../haptics';
import { EditMenu } from '../edit';
import { ShareReceiver } from '../receive';
import { SEND_IMAGE } from '../share';
import { startNotifications, stopNotifications, notification, notificationClick } from '../notifications';
import { refreshPush } from '../push';
import { KeyboardWindow } from '../keyboard';
import { pick } from '../picker';
import { publishCards } from '../surfaces/cards';
import { RESTORE_TASK, TaskFloat } from '../surfaces/TaskFloat';
import { TaskStatus } from '../surfaces/status';
import { routeUrl } from '../routes';
import tern from 'libentry.so';

export default class EntryAbility extends UIAbility {
  private keyboard?: KeyboardWindow;
  private main?: window.Window;
  private startupFailed: boolean = false;
  private scanning: boolean = false;
  private tasks: TaskStatus = new TaskStatus();
  private taskFloat: TaskFloat = new TaskFloat();
  private restoreTask = (): void => {
    this.taskFloat.restore();
  };
  private edits?: EditMenu;
  private shares: ShareReceiver = new ShareReceiver();
  private shareError?: Resource;
  private loaded: boolean = false;
  private bottomInset: number = 0;

  private reportShareError = (message?: Resource): void => {
    this.shareError = message ?? this.shareError;
    if (this.loaded && this.main && this.shareError) {
      try {
        this.main.getUIContext().getPromptAction().showToast({ message: this.shareError });
        this.shareError = undefined;
      } catch (error) {
        hilog.warn(0, 'Tern', 'Cannot show share error (%{public}d)', error.code);
      }
    }
  };

  private openPairingLink(uri: string): boolean {
    if (uri.length > 1024 || !uri.startsWith('tern://pair?') || uri.includes('\0')) {
      return false;
    }
    tern.openUrl(uri);
    return true;
  }

  private async scan(): Promise<void> {
    if (this.scanning || !this.main) {
      return;
    }
    const main = this.main;
    this.scanning = true;
    try {
      const result = await scanBarcode.startScanForResult(this.context, {
        scanTypes: [scanCore.ScanType.QR_CODE], enableAlbum: true
      });
      if (main === this.main && !this.openPairingLink(result.originalValue.trim())) {
        main.getUIContext().getPromptAction().showToast({ message: $r('app.string.invalid_code') });
      }
    } catch (error) {
      if (error.code !== 1000500002 && main === this.main) {
        hilog.warn(0, 'Tern', 'QR scan failed (%{public}d)', error.code);
        try {
          main.getUIContext().getPromptAction().showToast({ message: $r('app.string.scan_failed') });
        } catch (toastError) {
          hilog.warn(0, 'Tern', 'Cannot show scan error (%{public}d)', toastError.code);
        }
      }
    } finally {
      this.scanning = false;
    }
  }

  private async reportFailure(): Promise<void> {
    if (!this.main || !this.startupFailed) {
      return;
    }
    this.startupFailed = false;
    hilog.error(0, 'Tern', 'Native startup failed');
    try {
      await this.main.getUIContext().getPromptAction().showDialog({
        message: $r('app.string.startup_failed'), buttons: [{ text: $r('app.string.close'), color: '' }]
      });
    } catch (error) {
      hilog.warn(0, 'Tern', 'Cannot show startup error (%{public}d)', error.code);
    }
    try {
      await this.context.terminateSelf();
    } catch (error) {
      hilog.warn(0, 'Tern', 'Cannot close failed ability (%{public}d)', error.code);
    }
  }

  private updateInsets = (): void => {
    const main = this.main;
    if (!main) {
      return;
    }
    try {
      const rect = main.getWindowProperties().windowRect;
      tern.origin(rect.left, rect.top);
      const system = main.getWindowAvoidArea(window.AvoidAreaType.TYPE_SYSTEM);
      const cutout = main.getWindowAvoidArea(window.AvoidAreaType.TYPE_CUTOUT);
      const navigation = main.getWindowAvoidArea(window.AvoidAreaType.TYPE_NAVIGATION_INDICATOR);
      const keyboard = main.getWindowAvoidArea(window.AvoidAreaType.TYPE_KEYBOARD);
      this.bottomInset = Math.max(system.bottomRect.height, cutout.bottomRect.height, navigation.bottomRect.height);
      tern.insets(
        Math.max(system.leftRect.width, cutout.leftRect.width, navigation.leftRect.width),
        Math.max(system.topRect.height, cutout.topRect.height, navigation.topRect.height),
        Math.max(system.rightRect.width, cutout.rightRect.width, navigation.rightRect.width),
        this.bottomInset,
        keyboard.bottomRect.height
      );
    } catch (error) {
      hilog.warn(0, 'Tern', 'Cannot read safe area (%{public}d)', error.code);
    }
  };

  private network?: connection.NetConnection;
  private route?: number;
  private validated: boolean = false;

  private checkRoute = (): void => {
    if (!this.network) {
      return;
    }
    try {
      const current = connection.getDefaultNetSync();
      const changed = this.route !== current.netId;
      if (changed) {
        this.route = current.netId;
        this.validated = false;
        tern.networkChanged(current.netId > 0);
      }
      if (current.netId <= 0) {
        return;
      }
      const caps = connection.getNetCapabilitiesSync(current).networkCap;
      if (!caps || caps.includes(connection.NetCap.NET_CAPABILITY_CHECKING_CONNECTIVITY)) {
        return;
      }
      const validated = caps.includes(connection.NetCap.NET_CAPABILITY_VALIDATED);
      if (!changed && validated && !this.validated) {
        tern.networkChanged(true);
      }
      this.validated = validated;
    } catch (error) {
      hilog.warn(0, 'Tern', 'Cannot determine default network (%{public}d)', error.code);
    }
  };

  private async service(op: string, args: string[]): Promise<void> {
    try {
      if (op === 'scan') {
        await this.scan();
      } else if (op === 'pick') {
        await pick(this.context, args);
      } else if (op === 'taskStatus') {
        if (this.tasks.update(args, Date.now())) {
          publishCards(this.context, this.tasks.card);
        }
        this.taskFloat.update(this.tasks);
      } else if (op === 'ternRoute' && args[0] === 'float') {
        await this.taskFloat.toggle(this.context, this.tasks, args[1] === '1');
      } else if (op.startsWith('notify')) {
        notification(this.context, op, args);
      } else if (op === 'shareFailed') {
        this.reportShareError($r('app.string.share_invalid'));
      } else if (op === 'failed') {
        this.startupFailed = true;
        await this.reportFailure();
      } else if (op === 'haptic') {
        await haptic(args[0]);
      } else if (op === 'presented') {
        hilog.info(0, 'Tern', 'First frame presented');
      } else if (op === 'edit') {
        if (!this.main) {
          tern.edit(args[0], -1);
          return;
        }
        this.edits?.close();
        this.edits = new EditMenu(args);
        await this.edits.open(this.main.getUIContext(), this.bottomInset);
      } else if (op === 'message') {
        if (!this.main) {
          tern.answer(args[0], -1);
          return;
        }
        const buttons: promptAction.Button[] = args.slice(4).map((text: string): promptAction.Button => {
          return { text: text, color: '' };
        });
        const result = await this.main.getUIContext().getPromptAction().showDialog({
          title: args[2], message: args[3], buttons: buttons
        });
        tern.answer(args[0], result.index);
      } else if (op === 'link') {
        await this.context.openLink(args[0]);
      } else if (op === 'awake') {
        await this.main?.setWindowKeepScreenOn(args[0] === '1');
      }
    } catch (error) {
      hilog.warn(0, 'Tern', '%{public}s failed (%{public}d)', op, error.code);
      if (op === 'pick') {
        tern.picked(args[0], [], []);
      } else if (op === 'edit') {
        tern.edit(args[0], -1);
      } else if (op === 'message') {
        tern.answer(args[0], error.code === 100001 ? Number(args[1]) : -1);
      }
    }
  }

  onCreate(want: Want, launch: AbilityConstant.LaunchParam): void {
    this.context.eventHub.on(RESTORE_TASK, this.restoreTask);
    hilog.info(0, 'Tern', 'Ability created');
    startNotifications(this);
    tern.locale(i18n.System.getSystemLanguage(), i18n.System.is24HourClock());
    tern.init(this.context.filesDir, this.context.cacheDir, (op: string, args: string[]) => {
      this.service(op, args);
    });
    this.onNewWant(want, launch);
    this.network = connection.createNetConnection();
    this.network.on('netAvailable', this.checkRoute);
    this.network.on('netLost', this.checkRoute);
    this.network.on('netCapabilitiesChange', this.checkRoute);
    this.network.register((error) => {
      if (error) {
        hilog.warn(0, 'Tern', 'Network monitoring unavailable (%{public}d)', error.code);
      }
      this.checkRoute();
    });
  }

  onNewWant(want: Want, launch: AbilityConstant.LaunchParam): void {
    if (launch.launchReason === AbilityConstant.LaunchReason.APP_RECOVERY ||
      launch.launchReason === AbilityConstant.LaunchReason.CONTINUATION) {
      return;
    }
    if (want.action === SEND_IMAGE) {
      this.shares.receive(want, this.context.abilityInfo.bundleName, this.reportShareError);
      return;
    }
    const id = notificationClick(want, launch);
    if (id) {
      tern.clicked(id);
      return;
    }
    const route = routeUrl(want.parameters?.['ternRoute']);
    if (route) {
      tern.openUrl(route);
    } else if (want.uri) {
      this.openPairingLink(want.uri);
    }
  }

  onDestroy(): void {
    this.context.eventHub.off(RESTORE_TASK, this.restoreTask);
    this.taskFloat.foreground();
    this.taskFloat.close();
    this.edits?.close();
    this.shares.stop();
    this.network?.unregister(() => {});
    this.network = undefined;
    stopNotifications();
    tern.stop();
  }

  onWindowStageCreate(stage: window.WindowStage): void {
    try {
      const main = stage.getMainWindowSync();
      this.main = main;
      this.keyboard = new KeyboardWindow(main);
      main.setImmersiveModeEnabledState(true);
      this.onConfigurationUpdate(this.context.config);
      main.on('avoidAreaChange', this.updateInsets);
      main.on('windowRectChange', this.updateInsets);
      this.updateInsets();
      stage.loadContent('pages/Index').then(() => {
        this.loaded = true;
        this.reportShareError();
        return this.reportFailure();
      }).catch(() => {
        this.startupFailed = true;
        this.reportFailure();
      });
    } catch (error) {
      throw new Error(`Failed to open Tern window (${error.code}): ${error.message}`);
    }
  }

  async onConfigurationUpdate(config: Configuration): Promise<void> {
    const main = this.main;
    if (!main) {
      return;
    }
    const dark = config.colorMode === ConfigurationConstant.ColorMode.COLOR_MODE_DARK;
    try {
      const scale = main.getWindowDensityInfo().systemDensity;
      tern.config(scale > 0 ? scale : 1, config.fontSizeScale ?? 1, dark);
      await main.setWindowSystemBarProperties({ isStatusBarLightIcon: dark, isNavigationBarLightIcon: dark });
    } catch (error) {
      hilog.warn(0, 'Tern', 'Cannot apply window configuration (%{public}d)', error.code);
    }
  }

  onWindowStageDestroy(): void {
    this.taskFloat.foreground();
    this.taskFloat.close();
    this.edits?.close();
    this.loaded = false;
    const main = this.main;
    this.keyboard?.close();
    this.keyboard = undefined;
    this.main = undefined;
    try {
      main?.off('avoidAreaChange', this.updateInsets);
      main?.off('windowRectChange', this.updateInsets);
    } catch (error) {
      hilog.warn(0, 'Tern', 'Window no longer available (%{public}d)', error.code);
    }
  }

  onMemoryLevel(level: AbilityConstant.MemoryLevel): void {
    switch (level) {
      case AbilityConstant.MemoryLevel.MEMORY_LEVEL_LOW:
      case AbilityConstant.MemoryLevel.MEMORY_LEVEL_CRITICAL:
      case AbilityConstant.MemoryLevel.MEMORY_LEVEL_BACKGROUND_LOW:
      case AbilityConstant.MemoryLevel.MEMORY_LEVEL_BACKGROUND_CRITICAL:
        tern.lowMemory();
        break;
    }
  }

  onForeground(): void {
    this.taskFloat.foreground(this.main);
    refreshPush();
    this.checkRoute();
    this.updateInsets();
    this.keyboard?.refreshFocus();
    tern.foreground(true);
  }

  onBackground(): void {
    this.taskFloat.foreground();
    this.edits?.close();
    tern.foreground(false);
  }
}
