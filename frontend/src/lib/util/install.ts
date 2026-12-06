// Which hint Settings › Appearance gives about installing Rollcall as an app.

export type InstallHint =
	/** Nothing useful to say: this browser can't install web apps. */
	| 'none'
	/** Already running as an installed app. */
	| 'installed'
	/** Opened over plain HTTP, where browsers refuse to install. */
	| 'insecure'
	/** The browser offered to install (Chrome, Edge and others): show a button. */
	| 'prompt'
	/** iPhone and iPad: through the Share menu, in any browser. */
	| 'ios'
	/** Any other browser: through its own menu, if it can. */
	| 'menu';

export type InstallEnv = {
	/** HTTPS or localhost. */
	secure: boolean;
	/** Whether the browser has service workers at all. */
	worker: boolean;
	/** Running in its own window, from the home screen or dock. */
	standalone: boolean;
	/** Whether the browser has offered to install. */
	prompt: boolean;
	userAgent: string;
	touchPoints: number;
};

/** iPhones and iPads; an iPad says it's a Mac, but a Mac has no touch screen. */
export function isIos(userAgent: string, touchPoints: number): boolean {
	return /iPad|iPhone|iPod/.test(userAgent) || (/Macintosh/.test(userAgent) && touchPoints > 1);
}

export function installHint(env: InstallEnv): InstallHint {
	if (env.standalone) return 'installed';
	if (!env.secure) return 'insecure';
	if (env.prompt) return 'prompt';
	if (isIos(env.userAgent, env.touchPoints)) return 'ios';
	return env.worker ? 'menu' : 'none';
}
