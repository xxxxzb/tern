import { abilityAccessCtrl, common } from '@kit.AbilityKit';
import { floatView, window } from '@kit.ArkUI';
import { hilog } from '@kit.PerformanceAnalysisKit';
import { TaskStatus, updated } from './status';

enum Phase {
  Idle,
  Opening,
  Running,
  Stopping
}

export class TaskFloat {
  private front?: window.Window;
  private controller?: floatView.FloatViewController;
  private storage?: LocalStorage;
  private phase: Phase = Phase.Idle;
  private generation: number = 0;

  foreground(main?: window.Window): void {
    this.front = main;
    this.generation++;
  }

  update(status: TaskStatus): void {
    this.storage?.setOrCreate('status', status.current);
    this.storage?.setOrCreate('updated', updated(status.changedAt));
  }

  private notice(message: Resource): void {
    try {
      this.front?.getUIContext().getPromptAction().showToast({ message: message });
    } catch (error) {
      hilog.warn(0, 'Tern', 'Cannot show Float View notice (%{public}d)', error.code);
    }
  }

  private release(controller: floatView.FloatViewController): void {
    if (controller === this.controller) {
      this.controller = undefined;
      this.storage = undefined;
      this.phase = Phase.Idle;
      try {
        controller.offStateChange();
      } catch (error) {
        hilog.warn(0, 'Tern', 'Cannot detach Float View (%{public}d)', error.code);
      }
    }
  }

  async close(): Promise<void> {
    const controller = this.controller;
    if (!controller || this.phase === Phase.Stopping) {
      return;
    }
    try {
      this.phase = Phase.Stopping;
      await controller.stop();
    } catch (error) {
      hilog.warn(0, 'Tern', 'Cannot stop Float View (%{public}d)', error.code);
      if (this.controller === controller && this.front) {
        this.phase = Phase.Running;
        this.notice($r('app.string.float_failed'));
      } else {
        this.release(controller);
      }
    }
  }

  async toggle(context: common.UIAbilityContext, status: TaskStatus): Promise<void> {
    if (!this.front || (this.phase !== Phase.Idle && this.phase !== Phase.Running)) {
      return;
    }
    if (this.controller) {
      await this.close();
      return;
    }
    const generation = this.generation;
    this.phase = Phase.Opening;
    try {
      if (!canIUse('SystemCapability.Window.SessionManager') || !floatView.isFloatViewEnabled()) {
        this.notice($r('app.string.float_unsupported'));
        return;
      }
      const manager = abilityAccessCtrl.createAtManager();
      const granted = abilityAccessCtrl.GrantStatus.PERMISSION_GRANTED;
      if (manager.checkAccessTokenSync(context.applicationInfo.accessTokenId, 'ohos.permission.FLOAT_VIEW') !== granted) {
        const result = await manager.requestPermissionsFromUser(context, ['ohos.permission.FLOAT_VIEW']);
        if (this.generation !== generation) {
          return;
        }
        if (result.authResults[0] !== granted) {
          this.notice($r('app.string.float_permission'));
          return;
        }
      }
      const controller = await floatView.create({
        context: context, templateType: floatView.FloatViewTemplateType.ROUNDED_RECTANGLE
      });
      if (this.generation !== generation) {
        return;
      }
      this.controller = controller;
      controller.onStateChange((info: floatView.FloatViewStateChangeInfo) => {
        if (this.controller !== controller) {
          return;
        }
        if (info.state === floatView.FloatViewState.STARTED && this.phase === Phase.Opening) {
          this.phase = Phase.Running;
        }
        if (info.state === floatView.FloatViewState.STOPPED || info.state === floatView.FloatViewState.ERROR) {
          this.release(controller);
          if (info.state === floatView.FloatViewState.ERROR) {
            this.notice($r('app.string.float_failed'));
          }
        }
      });
      this.storage = new LocalStorage();
      this.storage.setOrCreate('activate', () => {
        controller.restoreMainWindow().catch(() => {
          hilog.warn(0, 'Tern', 'Cannot restore main window');
        });
      });
      this.update(status);
      await controller.setUIContext('pages/FloatTask', this.storage);
      if (this.generation !== generation || this.controller !== controller) {
        this.release(controller);
        return;
      }
      await controller.start();
    } catch (error) {
      if (this.controller) {
        this.release(this.controller);
      }
      hilog.warn(0, 'Tern', 'Float View unavailable (%{public}d)', error.code);
      this.notice(error.code === 201 ? $r('app.string.float_permission') : $r('app.string.float_failed'));
    } finally {
      if (!this.controller) {
        this.phase = Phase.Idle;
      }
    }
  }
}
