import { expect, it } from 'vitest';
import { localAddress } from './localAddress.ts';

it.each([
	'http://localhost:3000/quote#a',
	'http://nas/quote',
	'http://rollcall.local',
	'http://rollcall.home.arpa',
	'http://192.168.1.20:8080',
	'http://10.0.0.4',
	'http://172.20.0.2',
	'http://127.0.0.1',
	'http://[::1]:8080',
	'http://[fd00::5]'
])('%s stays on the network', (url) => expect(localAddress(url)).toBe(true));

it.each([
	'https://rollcall.example.com/quote#a',
	'http://203.0.113.7',
	'http://172.32.0.2',
	'http://[2001:db8::1]',
	'https://local.example.com'
])('%s can be reached', (url) => expect(localAddress(url)).toBe(false));
