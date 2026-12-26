import { vibrator } from '@kit.SensorServiceKit';

export async function haptic(effectId: string): Promise<void> {
  if (!canIUse('SystemCapability.Sensors.MiscDevice')) {
    return;
  }
  if (!vibrator.isSupportEffectSync(effectId)) {
    effectId = vibrator.HapticFeedback.EFFECT_SOFT;
    if (!vibrator.isSupportEffectSync(effectId)) {
      return;
    }
  }
  await vibrator.startVibration({ type: 'preset', effectId, count: 1 }, { usage: 'touch' });
}
