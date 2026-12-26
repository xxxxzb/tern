const cardLifetime = 30 * 60 * 1000;
const links: string[] = ['online', 'partial', 'offline', 'unpaired', 'pending'];
const states: string[] = ['unknown', 'idle', 'running', 'waiting', 'failed', 'finished'];

function count(value: string): boolean {
  const n = Number(value);
  return Number.isSafeInteger(n) && n >= 0 && String(n) === value;
}

function two(value: number): string {
  return value.toString().padStart(2, '0');
}

export function updated(at: number): string {
  if (at === 0) {
    return '';
  }
  const date = new Date(at);
  return `${date.getFullYear()}-${two(date.getMonth() + 1)}-${two(date.getDate())} ${two(date.getHours())}:${two(date.getMinutes())}`;
}

export class CardStatus {
  connection: string = 'unknown';
  attention: string = '';
  running: string = '';
  finished: string = '';
  at: number = 0;

  static read(args: string[], at: number): CardStatus {
    const status = new CardStatus();
    if (args.length !== 4 || !links.includes(args[0]) || !Number.isSafeInteger(at) || at <= 0 ||
      at > 8640000000000000 || !count(args[1]) || !count(args[2]) || !count(args[3])) {
      return status;
    }
    status.connection = args[0];
    if (status.connection === 'online' || status.connection === 'partial') {
      status.attention = args[1];
      status.running = args[2];
      status.finished = args[3];
    }
    status.at = at;
    return status;
  }

  fresh(now: number, lifetime: number = cardLifetime): boolean {
    return this.at > 0 && now >= this.at && (this.connection === 'unpaired' || now - this.at < lifetime);
  }

  sameCounts(other: CardStatus): boolean {
    return this.connection === other.connection && this.attention === other.attention &&
      this.running === other.running && this.finished === other.finished;
  }

  encode(): string {
    return [this.connection, this.attention || '0', this.running || '0', this.finished || '0', String(this.at)].join('|');
  }

  static decode(value: string): CardStatus {
    const fields = value.split('|');
    const time = fields.pop();
    return CardStatus.read(fields, Number(time));
  }
}

export class TaskStatus {
  card: CardStatus = new CardStatus();
  current: string = 'unknown';
  changedAt: number = 0;

  update(args: string[], at: number): boolean {
    const card = args.length === 5 ? CardStatus.read(args.slice(0, 4), at) : new CardStatus();
    const current = (card.connection === 'online' || card.connection === 'partial') &&
      states.includes(args[4]) ? args[4] : 'unknown';
    if (current !== this.current) {
      this.current = current;
      this.changedAt = card.at;
    }
    if (card.sameCounts(this.card) && (card.at === 0 || this.card.fresh(at, cardLifetime / 2))) {
      return false;
    }
    this.card = card;
    return true;
  }
}
