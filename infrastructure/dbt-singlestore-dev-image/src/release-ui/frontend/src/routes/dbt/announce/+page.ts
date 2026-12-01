// The announcement is no longer a dbt page: it covers the whole VDP release. Old links land on the new page.
import { redirect } from '@sveltejs/kit';
import type { PageLoad } from './$types';

export const load: PageLoad = ({ url }) => {
  redirect(307, `/announce${url.search}`);
};
