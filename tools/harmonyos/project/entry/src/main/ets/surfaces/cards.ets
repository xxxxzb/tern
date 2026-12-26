import { common } from '@kit.AbilityKit';
import { preferences } from '@kit.ArkData';
import { formBindingData, formProvider } from '@kit.FormKit';
import { hilog } from '@kit.PerformanceAnalysisKit';
import { CardStatus, updated } from './status';

function store(context: common.BaseContext): preferences.Preferences | undefined {
  try {
    return preferences.getPreferencesSync(context, { name: 'task_counts', storageType: preferences.StorageType.GSKV });
  } catch (error) {
    hilog.warn(0, 'Tern', 'Cannot open card cache (%{public}d)', error.code);
    return undefined;
  }
}

const prefix = 'form:';

export function trackCard(context: common.BaseContext, id: string, present: boolean): void {
  if (!/^[0-9]{1,20}$/.test(id)) {
    return;
  }
  try {
    const cache = store(context);
    if (present) {
      cache?.putSync(prefix + id, true);
    } else {
      cache?.deleteSync(prefix + id);
    }
  } catch (error) {
    hilog.warn(0, 'Tern', 'Cannot update card list (%{public}d)', error.code);
  }
}

function binding(snapshot: CardStatus): formBindingData.FormBindingData {
  const card = snapshot.fresh(Date.now()) ? snapshot : new CardStatus();
  return formBindingData.createFormBindingData({
    connection: card.connection,
    attention: card.attention,
    running: card.running,
    finished: card.finished,
    updated: updated(card.at)
  });
}

export function cachedCard(context: common.BaseContext): formBindingData.FormBindingData {
  try {
    const value = store(context)?.getSync('snapshot', '');
    if (typeof value === 'string') {
      return binding(CardStatus.decode(value));
    }
  } catch (error) {
    hilog.warn(0, 'Tern', 'Cannot read card status (%{public}d)', error.code);
  }
  return binding(new CardStatus());
}

export async function refreshCard(id: string, data: formBindingData.FormBindingData): Promise<void> {
  try {
    await formProvider.updateForm(id, data);
  } catch (error) {
    hilog.warn(0, 'Tern', 'Cannot update card (%{public}d)', error.code);
  }
}

let pending: CardStatus | undefined;
let publishing = false;

export async function publishCards(context: common.BaseContext, card: CardStatus): Promise<void> {
  if (!canIUse('SystemCapability.Ability.Form')) {
    return;
  }
  try {
    store(context)?.putSync('snapshot', card.encode());
  } catch (error) {
    hilog.warn(0, 'Tern', 'Cannot save card status (%{public}d)', error.code);
  }
  pending = card;
  if (publishing) {
    return;
  }
  publishing = true;
  try {
    while (pending) {
      const next = pending;
      pending = undefined;
      try {
        const cache = store(context);
        if (cache) {
          for (const key of Object.keys(cache.getAllSync())) {
            if (key.startsWith(prefix)) {
              await refreshCard(key.substring(prefix.length), binding(next));
            }
          }
        }
      } catch (error) {
        hilog.warn(0, 'Tern', 'Cannot list cards (%{public}d)', error.code);
      }
    }
  } finally {
    publishing = false;
  }
}
