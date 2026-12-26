import { Want } from '@kit.AbilityKit';
import { FormExtensionAbility, formBindingData, formInfo } from '@kit.FormKit';
import { cachedCard, refreshCard, trackCard } from './cards';

export default class TaskFormAbility extends FormExtensionAbility {
  onAddForm(want: Want): formBindingData.FormBindingData {
    const id = want.parameters?.[formInfo.FormParam.IDENTITY_KEY];
    if (typeof id === 'string') {
      trackCard(this.context, id, true);
    }
    return cachedCard(this.context);
  }

  onUpdateForm(formId: string): void {
    trackCard(this.context, formId, true);
    refreshCard(formId, cachedCard(this.context));
  }

  onRemoveForm(formId: string): void {
    trackCard(this.context, formId, false);
  }
}
