import { describe, expect, it } from 'vitest';
import { installHint, isIos, type InstallEnv } from './install.ts';

const IPHONE =
	'Mozilla/5.0 (iPhone; CPU iPhone OS 19_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/19.0 Mobile/15E148 Safari/604.1';
const IPAD_AS_MAC =
	'Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/19.0 Safari/605.1.15';
const ANDROID =
	'Mozilla/5.0 (Linux; Android 16; Pixel 9) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Mobile Safari/537.36';

const env = (over: Partial<InstallEnv> = {}): InstallEnv => ({
	secure: true,
	worker: true,
	standalone: false,
	prompt: false,
	userAgent: ANDROID,
	touchPoints: 5,
	...over
});

describe('isIos', () => {
	it('knows an iPhone, and an iPad that says it is a Mac', () => {
		expect(isIos(IPHONE, 5)).toBe(true);
		expect(isIos(IPAD_AS_MAC, 5)).toBe(true);
	});

	it('does not take a Mac or an Android phone for one', () => {
		expect(isIos(IPAD_AS_MAC, 0)).toBe(false);
		expect(isIos(ANDROID, 5)).toBe(false);
	});
});

describe('installHint', () => {
	it('says so when already installed, whatever else is true', () => {
		expect(installHint(env({ standalone: true }))).toBe('installed');
		expect(installHint(env({ standalone: true, secure: false, prompt: true }))).toBe('installed');
	});

	it('explains plain HTTP before anything else', () => {
		expect(installHint(env({ secure: false, worker: false }))).toBe('insecure');
		expect(installHint(env({ secure: false, userAgent: IPHONE }))).toBe('insecure');
	});

	it('offers the button when the browser offered to install', () => {
		expect(installHint(env({ prompt: true }))).toBe('prompt');
	});

	it('points at the Share menu on an iPhone or iPad', () => {
		expect(installHint(env({ userAgent: IPHONE }))).toBe('ios');
		expect(installHint(env({ userAgent: IPAD_AS_MAC }))).toBe('ios');
	});

	it('points at the browser menu otherwise, and says nothing without service workers', () => {
		expect(installHint(env())).toBe('menu');
		expect(installHint(env({ userAgent: IPAD_AS_MAC, touchPoints: 0 }))).toBe('menu');
		expect(installHint(env({ worker: false }))).toBe('none');
	});
});
