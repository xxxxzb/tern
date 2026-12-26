import { abilityAccessCtrl, common } from '@kit.AbilityKit';
import { floatingBall, floatView, window } from '@kit.ArkUI';
import { hilog } from '@kit.PerformanceAnalysisKit';
import { TaskStatus, updated } from './status';

export const RESTORE_TASK = 'restoreTask';

export class TaskFloatPage {
  static current?: TaskFloatPage;
  readonly storage: LocalStorage = new LocalStorage();

  private readonly hub: common.EventHub;

  constructor(hub: common.EventHub) {
    this.hub = hub;
  }

  requestRestore(): void {
    if (TaskFloatPage.current === this) {
      this.hub.emit(RESTORE_TASK);
    }
  }
}

export function taskLabel(status: string): Resource {
  switch (status) {
    case 'running': return $r('app.string.tasks_running');
    case 'waiting': return $r('app.string.float_waiting');
    case 'failed': return $r('app.string.float_failed_task');
    case 'finished': return $r('app.string.tasks_finished');
    case 'idle': return $r('app.string.float_idle');
    default: return $r('app.string.float_unknown');
  }
}

function ballParams(context: common.UIAbilityContext, current: string): floatingBall.FloatingBallParams {
  const params: floatingBall.FloatingBallParams = { template: floatingBall.FloatingBallTemplate.NORMAL, title: 'Tern' };
  try {
    params.content = context.resourceManager.getStringSync(taskLabel(current).id);
  } catch (error) {
    hilog.warn(0, 'Tern', 'Task label unavailable (%{public}d)', error.code);
  }
  return params;
}

enum Phase {
  Idle,
  Opening,
  Running,
  Stopping
}

export class TaskFloat {
  private front?: window.Window;
  private controller?: floatView.FloatViewController;
  private ball?: floatingBall.FloatingBallController;
  private collapsed: boolean = false;
  private current: string = 'unknown';
  private ballContext?: common.UIAbilityContext;
  private page?: TaskFloatPage;
  private phase: Phase = Phase.Idle;
  private generation: number = 0;

  foreground(main?: window.Window): void {
    this.front = main;
    this.generation++;
  }

  update(status: TaskStatus): void {
    this.page?.storage.setOrCreate('status', status.current);
    this.page?.storage.setOrCreate('updated', updated(status.changedAt));
    if (this.current !== status.current) {
      this.current = status.current;
      this.refreshBall();
    }
  }

  private async refreshBall(): Promise<void> {
    if (!this.ball || !this.collapsed || !this.ballContext) {
      return;
    }
    try {
      await this.ball.updateFloatingBall(ballParams(this.ballContext, this.current));
    } catch (error) {
      hilog.warn(0, 'Tern', 'Cannot update floating ball (%{public}d)', error.code);
    }
  }

  private async bindBall(context: common.UIAbilityContext, controller: floatView.FloatViewController): Promise<void> {
    try {
      const manager = abilityAccessCtrl.createAtManager();
      if (manager.checkAccessTokenSync(context.applicationInfo.accessTokenId, 'ohos.permission.USE_FLOAT_BALL') !==
        abilityAccessCtrl.GrantStatus.PERMISSION_GRANTED || !floatingBall.isFloatingBallEnabled()) {
        return;
      }
      const ball = await floatingBall.create({ context });
      if (this.controller !== controller || !this.front) {
        return;
      }
      await floatView.bind(controller, ball, ballParams(context, this.current));
      if (this.controller !== controller) {
        await floatView.unbind(controller, ball);
        return;
      }
      this.ball = ball;
      this.ballContext = context;
    } catch (error) {
      hilog.warn(0, 'Tern', 'Floating ball unavailable (%{public}d)', error.code);
    }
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
      if (this.ball) {
        floatView.unbind(controller, this.ball).catch(() => {
          hilog.warn(0, 'Tern', 'Cannot detach floating ball');
        });
      }
      this.collapsed = false;
      this.ball = undefined;
      this.ballContext = undefined;
      this.controller = undefined;
      if (TaskFloatPage.current === this.page) {
        TaskFloatPage.current = undefined;
      }
      this.page = undefined;
      this.phase = Phase.Idle;
      try {
        controller.offStateChange();
      } catch (error) {
        hilog.warn(0, 'Tern', 'Cannot detach Float View (%{public}d)', error.code);
      }
    }
  }

  async restore(): Promise<void> {
    const controller = this.controller;
    if (!controller || this.phase === Phase.Stopping) {
      return;
    }
    try {
      await controller.restoreMainWindow();
    } catch (error) {
      hilog.warn(0, 'Tern', 'Cannot restore main window (%{public}d)', error.code);
      return;
    }
    if (this.controller === controller) {
      await this.close();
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

  async toggle(context: common.UIAbilityContext, status: TaskStatus, ball: boolean = false): Promise<void> {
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
        this.collapsed = info.state === floatView.FloatViewState.IN_FLOATING_BALL;
        if (this.collapsed) {
          this.refreshBall();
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
      this.page = new TaskFloatPage(context.eventHub);
      this.update(status);
      TaskFloatPage.current = this.page;
      await controller.setUIContext('pages/FloatTask', this.page.storage);
      if (ball && this.generation === generation && this.controller === controller) {
        await this.bindBall(context, controller);
      }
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
