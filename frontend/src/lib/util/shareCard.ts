import { asset } from '$app/paths';
import type { Spool } from '#lib/api/types.ts';
import { grams, money, valueLeft } from '#lib/util/format.ts';
import { colorDots } from '#lib/util/colorDots.ts';
import { NO_COLOR, swatchLook } from '#lib/util/swatch.ts';

/** The card's size: the shape social sites show link previews in. */
const W = 1200;
const H = 630;
const FONT = 'system-ui, -apple-system, "Segoe UI", Roboto, sans-serif';
const BG = '#0f172a';
const INK = '#f8fafc';
const DIM = '#94a3b8';
const ACCENT = '#f97316';

function canvas(): [HTMLCanvasElement, CanvasRenderingContext2D] {
	const c = document.createElement('canvas');
	c.width = W;
	c.height = H;
	const ctx = c.getContext('2d');
	if (!ctx) throw new Error('This browser cannot draw images.');
	ctx.fillStyle = BG;
	ctx.fillRect(0, 0, W, H);
	return [c, ctx];
}

/** Text cut with an ellipsis to fit `max` pixels. */
function fit(ctx: CanvasRenderingContext2D, text: string, max: number): string {
	if (ctx.measureText(text).width <= max) return text;
	let t = text;
	while (t.length > 1 && ctx.measureText(t + '…').width > max) t = t.slice(0, -1);
	return t + '…';
}

function loadImage(src: string): Promise<HTMLImageElement | null> {
	return new Promise((done) => {
		const img = new Image();
		img.onload = () => done(img);
		img.onerror = () => done(null);
		img.src = src;
	});
}

/** The Rollcall mark and name in the bottom corner. */
async function signature(ctx: CanvasRenderingContext2D) {
	const logo = await loadImage(asset('logo-mark.svg'));
	ctx.font = `500 22px ${FONT}`;
	ctx.fillStyle = DIM;
	ctx.textAlign = 'right';
	ctx.textBaseline = 'middle';
	ctx.fillText('Tracked with Rollcall', W - 56, H - 48);
	if (logo) {
		const w = ctx.measureText('Tracked with Rollcall').width;
		ctx.drawImage(logo, W - 56 - w - 44, H - 66, 34, 36);
	}
	ctx.textAlign = 'left';
}

/**
 * A filament's color as a filled circle, the way the swatch shows it: several
 * colors side by side or blended outwards, see-through ones thinner, and a
 * light touch of the finish.
 */
function colorDisc(ctx: CanvasRenderingContext2D, x: number, y: number, r: number, s: Spool) {
	const look = swatchLook(s);
	const colors = look.colors.length ? look.colors : [NO_COLOR];
	const n = colors.length;
	const circle = () => {
		ctx.beginPath();
		ctx.arc(x, y, r, 0, Math.PI * 2);
	};
	ctx.save();
	if (look.opacity !== null) {
		// Something lighter behind it, so thin color reads as see-through.
		circle();
		ctx.fillStyle = '#cbd5e1';
		ctx.fill();
		ctx.globalAlpha = look.opacity / 100;
	}
	if (look.kind === 'gradient') {
		const g = ctx.createRadialGradient(x, y, r * 0.34, x, y, r);
		colors.forEach((c, i) => g.addColorStop(i / (n - 1), c));
		circle();
		ctx.fillStyle = g;
		ctx.fill();
	} else {
		// One color fills the circle; more share it as equal parts, the second
		// of two on the right.
		colors.forEach((c, i) => {
			const from = Math.PI / 2 + (i * Math.PI * 2) / n;
			ctx.beginPath();
			if (n > 1) ctx.moveTo(x, y);
			ctx.arc(x, y, r, from, from + (Math.PI * 2) / n);
			ctx.closePath();
			ctx.fillStyle = c;
			ctx.fill();
		});
	}
	ctx.restore();

	ctx.save();
	circle();
	ctx.clip();
	const f = look.finish;
	if (f === 'glossy' || f === 'silk' || f === 'translucent') {
		const g = ctx.createRadialGradient(x - r * 0.4, y - r * 0.5, 0, x - r * 0.4, y - r * 0.5, r);
		g.addColorStop(0, `rgba(255,255,255,${f === 'silk' ? 0.6 : 0.45})`);
		g.addColorStop(1, 'rgba(255,255,255,0)');
		ctx.fillStyle = g;
		ctx.fillRect(x - r, y - r, r * 2, r * 2);
	} else if (f === 'sparkle') {
		// The same scatter every time: points along a spiral.
		ctx.fillStyle = 'rgba(255,255,255,0.85)';
		const count = Math.max(8, Math.round(r / 3));
		for (let i = 0; i < count; i++) {
			const d = r * Math.sqrt((i + 0.5) / count) * 0.95;
			const a = i * 2.4;
			ctx.beginPath();
			ctx.arc(x + Math.cos(a) * d, y + Math.sin(a) * d, Math.max(1, r / 60), 0, Math.PI * 2);
			ctx.fill();
		}
	} else if (f === 'glow') {
		const g = ctx.createRadialGradient(x, y, 0, x, y, r);
		g.addColorStop(0, 'rgba(255,255,255,0.55)');
		g.addColorStop(0.85, 'rgba(255,255,255,0)');
		ctx.fillStyle = g;
		ctx.fillRect(x - r, y - r, r * 2, r * 2);
	}
	ctx.restore();
}

/** A spool drawn from above: a ring of filament around a hub. */
function spoolDisc(ctx: CanvasRenderingContext2D, x: number, y: number, r: number, s: Spool) {
	colorDisc(ctx, x, y, r, s);
	ctx.lineWidth = 3;
	ctx.strokeStyle = 'rgba(255,255,255,0.25)';
	ctx.beginPath();
	ctx.arc(x, y, r, 0, Math.PI * 2);
	ctx.stroke();
	ctx.beginPath();
	ctx.arc(x, y, r * 0.32, 0, Math.PI * 2);
	ctx.fillStyle = BG;
	ctx.fill();
	ctx.stroke();
}

function toBlob(c: HTMLCanvasElement): Promise<Blob> {
	return new Promise((done, fail) =>
		c.toBlob((b) => (b ? done(b) : fail(new Error('Could not make the image.'))), 'image/png')
	);
}

/** One spool: its color, name, what's left and its tags. */
export async function spoolCard(s: Spool): Promise<Blob> {
	const [c, ctx] = canvas();
	spoolDisc(ctx, 300, 300, 190, s);
	const x = 560;
	const max = W - x - 56;
	ctx.textBaseline = 'alphabetic';
	ctx.fillStyle = INK;
	ctx.font = `700 64px ${FONT}`;
	ctx.fillText(fit(ctx, s.color_name, max), x, 170);
	ctx.fillStyle = DIM;
	ctx.font = `500 32px ${FONT}`;
	const line = [s.brand_name, s.material_code, s.product_name].filter(Boolean).join(' · ');
	ctx.fillText(fit(ctx, line, max), x, 222);

	ctx.fillStyle = INK;
	ctx.font = `700 52px ${FONT}`;
	ctx.fillText(grams(s.remaining_weight_g), x, 318);
	ctx.fillStyle = DIM;
	ctx.font = `500 26px ${FONT}`;
	ctx.fillText(`left · ${Math.round(s.remaining_pct)}%`, x, 356);
	// The bar of what's left.
	const pct = Math.min(1, Math.max(0, s.remaining_pct / 100));
	ctx.fillStyle = '#1e293b';
	ctx.fillRect(x, 380, max, 14);
	ctx.fillStyle = ACCENT;
	ctx.fillRect(x, 380, max * pct, 14);

	const tags = [
		s.status === 'sealed' ? 'sealed' : s.status === 'drying' ? 'drying' : null,
		s.spool_count > 1 ? `${s.spool_count} spools` : null,
		s.is_refill ? 'refill' : null,
		s.is_abrasive ? 'abrasive' : null
	].filter((t): t is string => !!t);
	let tx = x;
	ctx.font = `600 22px ${FONT}`;
	for (const t of tags) {
		const w = ctx.measureText(t).width + 28;
		if (tx + w > W - 56) break;
		ctx.strokeStyle = '#475569';
		ctx.lineWidth = 2;
		ctx.beginPath();
		ctx.roundRect(tx, 420, w, 38, 19);
		ctx.stroke();
		ctx.fillStyle = INK;
		ctx.fillText(t, tx + 14, 446);
		tx += w + 10;
	}
	await signature(ctx);
	return toBlob(c);
}

/** Your whole stock: how much, what it's worth, its colors and materials. */
export async function inventoryCard(spools: Spool[], title = 'My filament'): Promise<Blob> {
	const [c, ctx] = canvas();
	const stock = spools.filter((s) => s.status !== 'empty' && s.status !== 'archived');
	const rolls = stock.reduce((n, s) => n + s.spools_left, 0);
	const kg = stock.reduce((n, s) => n + Math.max(0, s.remaining_weight_g), 0) / 1000;
	const worth = new Map<string, number>();
	for (const s of stock) {
		const v = valueLeft(s);
		if (v != null) worth.set(s.currency, (worth.get(s.currency) ?? 0) + v);
	}
	ctx.fillStyle = INK;
	ctx.font = `700 56px ${FONT}`;
	ctx.fillText(fit(ctx, title, W - 112), 56, 104);
	ctx.fillStyle = DIM;
	ctx.font = `500 30px ${FONT}`;
	const parts = [
		`${rolls} ${rolls === 1 ? 'spool' : 'spools'}`,
		`${kg.toLocaleString('en-US', { maximumFractionDigits: 1 })} kg`,
		...[...worth].map(([cur, v]) => `${money(Math.round(v), cur)} worth`)
	];
	ctx.fillText(fit(ctx, parts.join(' · '), W - 112), 56, 152);

	const { dots, more } = colorDots(stock, 48);
	// Bigger dots for a smaller stock, in up to three rows.
	const r = dots.length <= 12 ? 40 : dots.length <= 30 ? 30 : 26;
	const cols = Math.floor((W - 112 + 12) / (r * 2 + 12));
	dots.forEach((s, i) => {
		const cx = 56 + r + (i % cols) * (r * 2 + 12);
		const cy = 230 + r + Math.floor(i / cols) * (r * 2 + 12);
		colorDisc(ctx, cx, cy, r, s);
		ctx.beginPath();
		ctx.arc(cx, cy, r, 0, Math.PI * 2);
		ctx.lineWidth = 2;
		ctx.strokeStyle = 'rgba(255,255,255,0.25)';
		ctx.stroke();
	});
	if (more > 0) {
		// 48 dots leave the end of the third row free.
		const mx = 56 + (dots.length % cols) * (r * 2 + 12);
		const my = 230 + r + Math.floor(dots.length / cols) * (r * 2 + 12);
		ctx.fillStyle = DIM;
		ctx.font = `500 22px ${FONT}`;
		const label = `+ ${more} more ${more === 1 ? 'color' : 'colors'}`;
		ctx.fillText(fit(ctx, label, W - 56 - mx), mx, my + 8);
	}

	// The materials with the most filament.
	const byMaterial = new Map<string, number>();
	for (const s of stock)
		byMaterial.set(s.material_code, (byMaterial.get(s.material_code) ?? 0) + s.remaining_weight_g);
	const top = [...byMaterial].sort((a, b) => b[1] - a[1]).slice(0, 4);
	const total = top.reduce((n, [, g]) => n + g, 0) || 1;
	const y = 470;
	let x = 56;
	const width = W - 112;
	const shades = [ACCENT, '#38bdf8', '#a3e635', '#c084fc'];
	top.forEach(([, g], i) => {
		const w = (width * g) / total;
		ctx.fillStyle = shades[i];
		ctx.fillRect(x, y, Math.max(2, w - 4), 16);
		x += w;
	});
	ctx.font = `600 22px ${FONT}`;
	let lx = 56;
	top.forEach(([m, g], i) => {
		const label = `${m} ${(g / 1000).toLocaleString('en-US', { maximumFractionDigits: 1 })} kg`;
		ctx.fillStyle = shades[i];
		ctx.fillRect(lx, y + 34, 14, 14);
		ctx.fillStyle = INK;
		ctx.fillText(label, lx + 22, y + 48);
		lx += ctx.measureText(label).width + 56;
	});
	await signature(ctx);
	return toBlob(c);
}

/** Hands the image to the device's share sheet, or saves it where sharing files isn't possible. */
export async function shareImage(
	blob: Blob,
	filename: string,
	title: string
): Promise<'shared' | 'saved'> {
	const file = new File([blob], filename, { type: 'image/png' });
	if (navigator.canShare?.({ files: [file] })) {
		try {
			await navigator.share({ files: [file], title });
			return 'shared';
		} catch (e) {
			// Closing the share sheet isn't a failure.
			if (e instanceof DOMException && e.name === 'AbortError') return 'shared';
		}
	}
	const url = URL.createObjectURL(blob);
	const a = document.createElement('a');
	a.href = url;
	a.download = filename;
	a.click();
	setTimeout(() => URL.revokeObjectURL(url), 10_000);
	return 'saved';
}
