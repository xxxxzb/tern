import { vibrator } from '@kit.SensorServiceKit';
import { hilog } from '@kit.PerformanceAnalysisKit';

export async function haptic(effectId: string): Promise<void> {
  if (!canIUse('SystemCapability.Sensors.MiscDevice')) {
    return;
  }
  try {
    if (!vibrator.isSupportEffectSync(effectId)) {
      const soft = vibrator.HapticFeedback.EFFECT_SOFT;
      if (effectId === soft || !vibrator.isSupportEffectSync(soft)) {
        return;
      }
      effectId = soft;
    }
    await vibrator.startVibration({ type: 'preset', effectId, count: 1 }, { usage: 'touch' });
  } catch (error) {
    hilog.debug(0, 'Tern', 'Touch feedback unavailable (%{public}d)', error.code);
  }
}
