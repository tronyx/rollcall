/** Whether an address only works on the network it's on: a name without a
 * dot, one kept for home networks, or a private or loopback IP. */
export function localAddress(url: string): boolean {
	let host: string;
	try {
		host = new URL(url).hostname.toLowerCase();
	} catch {
		return false;
	}
	if (host.startsWith('[')) return /^\[(::1\]|f[cd]|fe[89ab])/.test(host);
	const ip = /^(\d+)\.(\d+)\.\d+\.\d+$/.exec(host);
	if (ip) {
		const [a, b] = [Number(ip[1]), Number(ip[2])];
		return (
			a === 10 ||
			a === 127 ||
			(a === 192 && b === 168) ||
			(a === 172 && b >= 16 && b <= 31) ||
			(a === 169 && b === 254)
		);
	}
	return !host.includes('.') || /\.(local|localhost|lan|home|internal|home\.arpa)$/.test(host);
}
