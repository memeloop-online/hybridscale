import type {Inventory} from './inventory.ts';

type Report = {
  node: string, version: string, mode: string, snapshot_at: number,
  last_apply_at?: number, last_apply_ok?: boolean,
  plan: {
    report: {node: string, peers: number, findings: {level:string, check:string, message:string}[]},
    transaction: string | null
  }
};

export class Fleet {
  #inventory?: Inventory;
  #reports = new Map<string, Report & {received_at:number}>();

  update(view: Inventory) {
    if (this.#inventory && view.issued_at <= this.#inventory.issued_at) return;
    for (const name of this.#reports.keys()) {
      const old = this.#inventory?.topology.nodes.find(n => n.name === name);
      if (!view.topology.nodes.some(n => n.name === name && n.tailnet_ip === old?.tailnet_ip
          && n.pod_cidr === old?.pod_cidr)) this.#reports.delete(name);
    }
    this.#inventory = view;
  }

  accept(identity: string, input: Report, now: number) {
    const view = this.#inventory;
    if (!view || now >= view.expires_at) return 503;
    if (identity !== input?.node || !view.topology.nodes.some(n => n.name === identity)) return 403;
    const {version, mode, snapshot_at, last_apply_at, last_apply_ok, plan} = input;
    const report = plan?.report;
    if (report?.node !== identity || typeof version !== 'string' || typeof mode !== 'string'
        || !Number.isSafeInteger(snapshot_at) || !Number.isSafeInteger(report.peers)
        || !Array.isArray(report.findings)
        || !report.findings.every(f => f && [f.level,f.check,f.message].every(s => typeof s === 'string'))
        || !(plan.transaction === null || typeof plan.transaction === 'string')
        || (last_apply_ok != null && typeof last_apply_ok !== 'boolean')
        || (last_apply_at != null && !Number.isSafeInteger(last_apply_at))) return 400;
    this.#reports.set(identity, {
      node: identity, version, mode, received_at: now, snapshot_at, last_apply_at, last_apply_ok,
      plan: {transaction: plan.transaction, report: {
        node: identity, peers: report.peers,
        findings: report.findings.map(({level,check,message}) => ({level,check,message}))
      }}
    });
    return 204;
  }

  status() {
    if (!this.#inventory) return;
    const {cluster, issued_at, expires_at, topology} = this.#inventory;
    const nodes = topology.nodes.map(n => ({...n, report: this.#reports.get(n.name)}));
    return {cluster, issued_at, expires_at, nodes};
  }
}
