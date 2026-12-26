import { expect, test } from 'bun:test';
import { evaluate, observe } from './tailnet';

const ip = '100.64.0.2';
const ip6 = 'fd7a:115c:a1e0::2';
const ifconfig = `wlan0     Link encap:Ethernet
          inet6 addr: fe80::1/64 Scope: Link
rmnet0    Link encap:UNSPEC
          inet addr:10.0.0.1 Mask:255.255.255.0`;
const registry = '  CellularDataConnectionNetworkType = RADIO_TECHNOLOGY_NR\r\n';
const status = (RxBytes = 11, TxBytes = 21, address = ip, BackendState = 'Running') =>
	JSON.stringify({ BackendState, Peer: { phone: { TailscaleIPs: [address, ip6], RxBytes, TxBytes } } });
const inspect = (conn: number, from = ip, kind = 'remote') =>
	JSON.stringify({ clients: [{ conn, kind, identity: { hops: [{ from: ip }, { from }] } }] });
const sample = { ifconfig, registry, pid: '4321\n', status: status(), inspect: inspect(2) };
const initial = { baseline: undefined, missing: ['waiting'] };
const start = evaluate(initial, observe(ip, { ...sample, status: status(10, 20), inspect: inspect(1) }), 5000);
const check = (changes: Partial<typeof sample>) => evaluate(start, observe(ip, { ...sample, ...changes }), 4000).missing;

test('a fresh direct login and both counters increasing pass with Wi-Fi link-local only', () => {
	expect(check({})).toEqual([]);
	expect(check({ inspect: inspect(2, `phone (${ip})`), ifconfig: 'rmnet0: flags=UP\n  inet6 2001:db8::1/64' })).toEqual([]);
});

test('IPv6 must belong to the selected phone even if both peer counters grew', () => {
	for (const from of ['2001:db8::2', 'fd7a:115c:a1e0::3', 'phone (2001:db8::2)']) {
		expect(check({ inspect: inspect(2, from) })).not.toBeEmpty();
	}
	expect(check({ inspect: inspect(2, ip6) })).toEqual([]);
	expect(check({ inspect: inspect(2, `phone (${ip6})`) })).toEqual([]);
});

test('fallback diagnostics distinguish new public IPv6 and relay logins without exposing addresses', () => {
	const ipv6 = check({ inspect: inspect(2, '2001:db8::2') }).join();
	const relay = check({ inspect: inspect(2, 'relay') }).join();
	expect(ipv6).toContain('IPv6');
	expect(ipv6).not.toContain('2001:db8::2');
	expect(relay).toContain('relay');
	expect(check({ inspect: inspect(1, 'relay') }).join()).not.toContain('relay');
});

test('an old connection, a non-remote client or an earlier hop cannot prove a login', () => {
	for (const output of [inspect(1), inspect(2, ip, 'window'), inspect(2, 'relay'),
		inspect(2, 'phone (relay)'), inspect(2, ip + '0'), inspect(2, `phone (${ip}0)`)]) {
		expect(check({ inspect: output })).not.toBeEmpty();
	}
});

test('Wi-Fi addresses on any wlan, missing mobile data, other radios and absent app block success', () => {
	for (const line of ['wlan0\n  inet addr:192.0.2.1', 'wlan1: flags=UP\n  inet6 2001:db8::1/64']) {
		expect(check({ ifconfig: ifconfig + '\n' + line })).not.toBeEmpty();
	}
	expect(check({ ifconfig: ifconfig.replace('rmnet0', 'rmnet1') })).not.toBeEmpty();
	expect(check({ registry: registry.replace('_NR', '_LTE') })).not.toBeEmpty();
	expect(check({ pid: 'error 1' })).not.toBeEmpty();
});

test('only the configured running peer with both counters strictly above baseline passes', () => {
	for (const output of [status(10, 21), status(11, 20), status(0, 22), status(11, 21, ip + '0'),
		status(11, 21, ip, 'Stopped')]) {
		expect(check({ status: output })).not.toBeEmpty();
	}
});

test('a login during Wi-Fi or loss of 5G cannot carry over when cellular returns', () => {
	for (const change of [
		{ ifconfig: ifconfig + '\nwlan1\n  inet 192.0.2.1' },
		{ ifconfig: ifconfig.replace('rmnet0', 'rmnet1') },
		{ registry: registry.replace('_NR', '_LTE') },
	]) {
		const offline = observe(ip, { ...sample, ...change });
		expect(evaluate(initial, offline, 5000).baseline).toBeUndefined();
		const lost = evaluate(start, offline, 4000);
		expect(lost.baseline).toBeUndefined();
		const back = evaluate(lost, observe(ip, sample), 3000);
		expect(back.missing).not.toBeEmpty();
		const traffic = { ...sample, status: status(12, 22) };
		expect(evaluate(back, observe(ip, traffic), 2000).missing).not.toBeEmpty();
		expect(evaluate(back, observe(ip, { ...traffic, inspect: inspect(3) }), 1000).missing).toEqual([]);
	}
});

test('failed commands and malformed baselines cannot pass or leak command output', () => {
	for (const key of Object.keys(sample)) expect(check({ [key]: '' })).not.toBeEmpty();
	for (const change of [{ status: 'secret' }, { inspect: '{"clients":[{}]}' }]) {
		const failed = evaluate(initial, observe(ip, { ...sample, ...change }), 5000);
		const { missing } = evaluate(failed, observe(ip, sample), 4000);
		expect(missing).not.toBeEmpty();
		expect(failed.missing.join()).not.toContain(ip);
		expect(failed.missing.join()).not.toContain('secret');
	}
});

test('a partial or late sample preserves the last complete timeout diagnostics', () => {
	const last = evaluate(start, observe(ip, { ...sample, pid: '' }), 100);
	expect(last.missing).not.toBeEmpty();
	const partial = observe(ip, { ...sample, status: '', inspect: '' });
	expect(evaluate(last, partial, 0).missing).toEqual(last.missing);
	expect(evaluate(last, observe(ip, sample), -1).missing).toEqual(last.missing);
});
