// The hub's left panel alone: the clock and the machine, btop-like and quiet. Muted section names, monospace numbers,
// history as columns with a lighter top, thin meters. The specimen's margins are 16, so the panel is 32 smaller.
{
const [W, H] = (Q.get('size') ?? '600x760').split('x').map(Number);
draft({ id: 'system-stats', title: 'System panel', w: W, h: H, html: HUB.panel(W - 32, H - 32) });
}
