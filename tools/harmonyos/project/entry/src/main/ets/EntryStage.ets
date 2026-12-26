import { AbilityStage, appRecovery } from '@kit.AbilityKit';
import { hilog } from '@kit.PerformanceAnalysisKit';

export default class EntryStage extends AbilityStage {
  onCreate(): void {
    try {
      appRecovery.enableAppRecovery(
        appRecovery.RestartFlag.RESTART_WHEN_JS_CRASH | appRecovery.RestartFlag.RESTART_WHEN_CPP_CRASH,
        appRecovery.SaveOccasionFlag.SAVE_WHEN_ERROR, appRecovery.SaveModeFlag.SAVE_WITH_SHARED_MEMORY);
    } catch (error) {
      hilog.warn(0, 'Tern', 'System recovery unavailable (%{public}d)', error.code);
    }
  }
}
