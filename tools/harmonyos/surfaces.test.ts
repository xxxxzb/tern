import { describe, expect, test } from 'bun:test';
import { CardStatus, TaskStatus, updated } from './project/entry/src/main/ets/surfaces/status';

const now = new Date(2026, 4, 2, 9, 8).getTime();

describe('HarmonyOS task surfaces', () => {
  test('an empty cache never reports zero live tasks', () => {
    for (const value of ['', 'online|1|2|3', 'online|1|-1|2|123', 'online|9|2|1|NaN', 'host|1|2|3|123']) {
      const card = CardStatus.decode(value);
      expect(card.connection).toBe('unknown');
      expect(card.running).toBe('');
      expect(updated(card.at)).toBe('');
    }
    const card = CardStatus.read(['online', '0', '0', '0'], now);
    expect(card.running).toBe('0');
    expect(updated(card.at)).toBe('2026-05-02 09:08');
  });

  test('repeated frames and focus changes leave the card timestamp alone', () => {
    const status = new TaskStatus();
    const first = ['partial', '1', '2', '3', 'waiting'];
    expect(status.update(first, now)).toBe(true);
    expect(status.update(first, now + 1)).toBe(false);
    expect(status.update(['partial', '1', '2', '3', 'running'], now + 2)).toBe(false);
    expect(status.current).toBe('running');
    expect(status.changedAt).toBe(now + 2);
    expect(status.card.at).toBe(now);
    expect(status.card.encode()).toBe(`partial|1|2|3|${now}`);
    expect(CardStatus.decode(status.card.encode())).toEqual(status.card);
  });

  test('new reports renew unchanged counts before expiry and after a clock rollback', () => {
    const status = new TaskStatus();
    const report = ['online', '2', '1', '0', 'waiting'];
    status.update(report, now);
    const renewal = now + 15 * 60 * 1000;
    expect(status.update(report, renewal - 1)).toBe(false);
    expect(status.update(report, renewal)).toBe(true);
    expect(status.card.at).toBe(renewal);
    expect(status.update(report, renewal + 30 * 60 * 1000)).toBe(true);
    expect(status.changedAt).toBe(now);
    expect(status.update(report, now)).toBe(true);
    expect(status.card.at).toBe(now);
  });

  test('disconnect clears both surfaces even if the last counters are repeated', () => {
    const status = new TaskStatus();
    status.update(['online', '3', '2', '1', 'waiting'], now);
    expect(status.update(['offline', '3', '2', '1', 'waiting'], now + 1)).toBe(true);
    expect(status.current).toBe('unknown');
    expect(status.card.running).toBe('');
    expect(CardStatus.decode(status.card.encode()).attention).toBe('');
    expect(status.update(['unpaired', '0', '0', '0', 'idle'], now + 2)).toBe(true);
    expect(status.card.connection).toBe('unpaired');
    expect(status.current).toBe('unknown');
  });

  test('a connected host without a task report cannot show live zeros', () => {
    const status = new TaskStatus();
    status.update(['online', '0', '1', '2', 'running'], now);
    expect(status.update(['pending', '0', '0', '0', 'running'], now + 1)).toBe(true);
    expect(status.card.running).toBe('');
    expect(status.current).toBe('unknown');
    expect(CardStatus.decode(status.card.encode()).connection).toBe('pending');
  });

  test('only numeric counts and known states can reach a surface', () => {
    const status = new TaskStatus();
    status.update(['online', '1', '0', '2', 'private prompt'], now);
    expect(status.current).toBe('unknown');
    expect(status.card.attention).toBe('1');
    expect(status.card.encode()).not.toContain('private');
    for (const invalid of ['-1', ' 3', '1e2', '7:project', '0x10', '2.4', '']) {
      status.update(['online', '0', invalid, '2', 'running'], now);
      expect(status.card.connection).toBe('unknown');
      expect(status.current).toBe('unknown');
    }
  });
});
