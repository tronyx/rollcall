/** How this Rollcall was installed (`details.install` of `/api/about`, for admins). */
const INSTALLS: Record<string, string> = { docker: 'Docker', windows: 'Windows' };

export const installName = (install: string) => INSTALLS[install] ?? 'Without Docker';

/** What to do when a newer Rollcall is out. */
export const howToUpdate = (install?: string) =>
	install === 'windows'
		? 'Download the new installer and run it.'
		: 'Pull the new image or download, then restart.';
