export interface EditAction {
  label: string;
  paste: boolean;
  index: number;
}

export class EditRequest {
  readonly actions: EditAction[] = [];
  private id: string;
  private reply: (id: string, index: number) => void;

  constructor(args: string[], reply: (id: string, index: number) => void) {
    this.id = args[0];
    this.reply = reply;
    for (let i = 1; i < args.length; i += 2) {
      this.actions.push({ label: args[i], paste: args[i + 1] === 'paste', index: this.actions.length });
    }
  }

  get pending(): boolean {
    return this.id.length > 0;
  }

  finish(action?: EditAction, authorized: boolean = false): boolean {
    if (!this.pending) {
      return false;
    }
    const id = this.id;
    this.id = '';
    this.reply(id, action && (!action.paste || authorized) ? action.index : -1);
    return true;
  }
}
