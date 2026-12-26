import { isIPv4, isIPv6 } from 'node:net';

type Route = 'peer' | 'Tern relay' | 'public IPv6' | 'other';
type Observation = {
	wifi: boolean;
	cellular: boolean;
	nr: boolean;
	app: boolean;
	running: boolean;
	peer?: { rx: number; tx: number };
	clients?: Map<number, Route>;
};

function interfaces(output: string) {
	let name = '';
	let wifi = false;
	let cellular = false;
	for (const line of output.split(/\r?\n/)) {
		const address = line.match(/^\s*inet(6)?\s+(?:addr:\s*)?([^\s/%]+)/i);
		if (!address) {
			const header = line.match(/^(?:\s*(?=wlan|rmnet))?([^\s:]+)/);
			if (header) name = header[1];
			continue;
		}
		const ip = address[2];
		const usable = address[1]
			? isIPv6(ip) && !/^(?:fe[89ab]|ff|::1?$)/i.test(ip)
			: isIPv4(ip) && ip !== '0.0.0.0';
		if (name.startsWith('wlan') && usable) wifi = true;
		if (name === 'rmnet0' && usable) cellular = true;
	}
	return { wifi, cellular };
}

function json(output: string) {
	try {
		return JSON.parse(output);
	} catch {
		return null;
	}
}

function route(from: unknown, addresses: string[]): Route {
	if (typeof from !== 'string') return 'other';
	if (from === 'relay') return 'Tern relay';
	const node = /^([^\s()]+) \(([^()]+)\)$/.exec(from);
	const source = node && node[1] !== 'relay' ? node[2] : from;
	if (addresses.includes(source)) return 'peer';
	return isIPv6(source) && /^[23]/.test(source) ? 'public IPv6' : 'other';
}

function connections(output: string, addresses: string[]) {
	const clients = json(output)?.clients;
	if (!Array.isArray(clients)) return;
	const matches = new Map<number, Route>();
	for (const client of clients) {
		if (!Number.isSafeInteger(client?.conn) || client.conn < 0) return;
		if (client.kind !== 'remote') continue;
		const hops = client.identity?.hops;
		const from = Array.isArray(hops) ? hops.at(-1)?.from : undefined;
		matches.set(client.conn, route(from, addresses));
	}
	return matches;
}

export function observe(ip: string, output: {
	ifconfig: string; registry: string; pid: string; status: string; inspect: string;
}): Observation {
	const status = json(output.status);
	const peers = status?.Peer;
	const key = Object.keys(peers ?? {}).find(key => {
		const ips = peers[key]?.TailscaleIPs;
		return Array.isArray(ips) && ips.includes(ip);
	});
	const { RxBytes: rx, TxBytes: tx, TailscaleIPs: addresses = [] } = key ? peers[key] : {};
	const allowed = addresses.filter((address: string) =>
		address === ip || (isIPv6(address) && /^fd7a:115c:a1e0:/i.test(address)));
	return {
		...interfaces(output.ifconfig),
		nr: /^\s*CellularDataConnectionNetworkType\s*=\s*RADIO_TECHNOLOGY_NR\s*$/m.test(output.registry),
		app: /^[1-9]\d*(?:\s+[1-9]\d*)*$/.test(output.pid.trim()),
		running: status?.BackendState === 'Running',
		peer: Number.isSafeInteger(rx) && rx >= 0 && Number.isSafeInteger(tx) && tx >= 0 ? { rx, tx } : undefined,
		clients: connections(output.inspect, allowed),
	};
}

function ready(o: Observation): o is Required<Observation> {
	return !o.wifi && o.cellular && o.nr && o.running && !!o.peer && !!o.clients;
}

export function evaluate(
	previous: { baseline: Observation | undefined; missing: string[] },
	now: Observation,
	remainingMs: number,
) {
	if (remainingMs <= 0) return previous;
	const missing: string[] = [];
	if (now.wifi) missing.push('wlan has IPv4 or global IPv6');
	if (!now.cellular) missing.push('no rmnet0 address or ifconfig failed');
	if (!now.nr) missing.push('5G NR unconfirmed by TelephonyStateRegistry');
	if (!now.app) missing.push('Tern process not found on phone');
	if (!now.running) missing.push('Tailscale not running or status unavailable');
	if (!now.peer) missing.push('peer or traffic counters unavailable');
	if (!now.clients) missing.push('Tern inspect unavailable');
	if (!ready(now)) return { baseline: undefined, missing };

	const baseline = previous.baseline && ready(previous.baseline) ? previous.baseline : now;
	if (now.peer.rx <= baseline.peer.rx) missing.push('peer RxBytes did not increase');
	if (now.peer.tx <= baseline.peer.tx) missing.push('peer TxBytes did not increase');
	const fresh = new Set<Route>();
	for (const [conn, route] of now.clients) {
		if (!baseline.clients.has(conn)) fresh.add(route);
	}
	if (!fresh.has('peer')) {
		missing.push('no new Tern login from the selected Tailscale peer');
		if (fresh.has('Tern relay')) missing.push('observed a new Tern relay login');
		if (fresh.has('public IPv6')) missing.push('observed a new public IPv6 login');
	}
	return { baseline, missing };
}

function main() {
	const [id, ...extra] = Bun.argv.slice(2);
	const ip = Bun.env.TERN_TAILNET_PEER ?? '';
	const seconds = Number(Bun.env.TERN_TAILNET_TIMEOUT ?? '60');
	if (!id || extra.length || !isIPv4(ip) || !Number.isSafeInteger(seconds) || seconds <= 0) {
		console.error('Usage: bun tools/harmonyos/tailnet.ts <hdc target id>');
		console.error('Set TERN_TAILNET_PEER to the phone Tailnet IPv4 and optionally TERN_TAILNET_TIMEOUT to positive seconds.');
		return 2;
	}

	const deadline = performance.now() + seconds * 1000;
	function read(...cmd: string[]) {
		const timeout = Math.ceil(deadline - performance.now());
		if (timeout <= 0) return '';
		try {
			const result = Bun.spawnSync(cmd, { stdin: 'ignore', stdout: 'pipe', stderr: 'ignore', timeout });
			return result.success ? result.stdout.toString() : '';
		} catch {
			return '';
		}
	}
	const shell = (command: string) => read('hdc', '-t', id, 'shell', command);
	let result: ReturnType<typeof evaluate> = { baseline: undefined, missing: ['no complete sample before deadline'] };
	while (performance.now() < deadline) {
		const now = observe(ip, {
			ifconfig: shell('ifconfig'),
			registry: shell('hidumper -s TelephonyStateRegistry -a "-h"'),
			pid: shell('pidof io.github.xxxxzb.tern'),
			status: read('tailscale', 'status', '--json'),
			inspect: read('tern', 'inspect', '--json'),
		});
		const remaining = deadline - performance.now();
		const next = evaluate(result, now, remaining);
		if (!result.baseline && next.baseline) {
			console.log('Baseline ready. Reopen Tern on the phone to establish a new connection.');
		}
		result = next;
		if (!result.missing.length) {
			console.log('5G NR, new Tern login and bidirectional Tailscale traffic observed.');
			return 0;
		}
		if (remaining > 0) Bun.sleepSync(Math.min(1000, remaining));
	}
	console.error('5G Tailscale check timed out.', result.missing.join('; '));
	return 1;
}

if (import.meta.main) process.exitCode = main();
