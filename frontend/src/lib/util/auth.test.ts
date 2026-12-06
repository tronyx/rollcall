import { describe, expect, it } from 'vitest';
import {
	expiryNote,
	mayWrite,
	ROLES,
	roleLabel,
	safeNext,
	scopeLabel,
	TOKEN_LIFETIMES,
	TOKEN_SCOPES,
	tokenExpired
} from './auth.ts';

describe('safeNext', () => {
	it('keeps paths on this site', () => {
		expect(safeNext('/spools/abc?tab=1')).toBe('/spools/abc?tab=1');
		expect(safeNext('/')).toBe('/');
	});
	it('refuses other sites and junk', () => {
		expect(safeNext(null)).toBe('/');
		expect(safeNext('')).toBe('/');
		expect(safeNext('https://evil.example')).toBe('/');
		expect(safeNext('//evil.example')).toBe('/');
		expect(safeNext('/\\evil.example')).toBe('/');
		expect(safeNext('javascript:alert(1)')).toBe('/');
	});
});

describe('mayWrite', () => {
	it('lets admins and members change things, and not a view-only account', () => {
		expect(mayWrite({ role: 'admin' })).toBe(true);
		expect(mayWrite({ role: 'member' })).toBe(true);
		expect(mayWrite({ role: 'viewer' })).toBe(false);
	});
	it('lets nobody change things while no one is signed in', () => {
		expect(mayWrite(null)).toBe(false);
		expect(mayWrite(undefined)).toBe(false);
	});
	it('treats an account from an older server, with no role, as before', () => {
		expect(mayWrite({})).toBe(true);
	});
});

describe('role and scope names', () => {
	it('names every role and scope the server knows', () => {
		expect(ROLES.map((r) => r.value)).toEqual(['admin', 'member', 'viewer']);
		expect(roleLabel('viewer')).toBe('View only');
		expect(roleLabel(undefined)).toBe('Member');
		expect(TOKEN_SCOPES.map((s) => s.value).sort()).toEqual(['full', 'read', 'write']);
		// New tokens start as the first one offered.
		expect(TOKEN_SCOPES[0].value).toBe('write');
		expect(scopeLabel('read')).toBe('Read only');
		// A token from a server that doesn't say is one from before scopes.
		expect(scopeLabel(undefined)).toBe('Full access');
	});
	it('offers no expiry first', () => {
		expect(TOKEN_LIFETIMES[0].days).toBe(0);
	});
});

describe('token expiry', () => {
	const day = (iso: string) => iso.slice(0, 10);
	const now = new Date('2026-12-05T12:00:00Z');
	it('says nothing for a token that never expires', () => {
		expect(expiryNote({ expires_at: null }, day, now)).toBeNull();
		expect(tokenExpired({ expires_at: null }, now)).toBe(false);
	});
	it('says when it will expire', () => {
		const t = { expires_at: '2027-01-04T12:00:00Z', expired: false };
		expect(expiryNote(t, day, now)).toBe('Expires 2027-01-04');
		expect(tokenExpired(t, now)).toBe(false);
	});
	it('says when it has, by the clock or by the server', () => {
		const past = { expires_at: '2026-12-01T00:00:00Z' };
		expect(expiryNote(past, day, now)).toBe('Expired 2026-12-01');
		expect(tokenExpired(past, now)).toBe(true);
		// The server's word counts when this device's clock is behind.
		const told = { expires_at: '2026-12-05T13:00:00Z', expired: true };
		expect(expiryNote(told, day, now)).toBe('Expired 2026-12-05');
		expect(tokenExpired(told, now)).toBe(true);
	});
});
