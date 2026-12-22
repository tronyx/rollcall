// What the entry and the root layout import as they load, from the client
// build (the `rollcall-startup` plugin in vite.config.ts): empty in
// development.
declare module 'virtual:rollcall-startup' {
	const files: string[];
	export default files;
}
