// Invoices moved to the Shop; old links still land there.
import { redirect } from '@sveltejs/kit';
import { resolve } from '$app/paths';
import type { PageLoad } from './$types';

export const load: PageLoad = ({ url, params }) => {
	redirect(308, resolve('/shop/orders/[id]/invoice', { id: params.id }) + url.search);
};
