// The hub's status, shared by every page; refreshed on demand and every 15 s.
import { api, message } from './api/client';
import type { Status } from './api/client';

class Hub {
  status = $state<Status | null>(null);
  error = $state<string | null>(null);

  async refresh() {
    try {
      this.status = await api.status();
      this.error = null;
    } catch (e) {
      this.error = message(e);
    }
    return this.status;
  }
}

export const hub = new Hub();
