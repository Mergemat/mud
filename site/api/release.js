// MUD 0.2.0 expects a direct response from mud.omarov.sh. Follow GitHub's
// asset redirects here, without forwarding any visitor headers or cookies.
export const config = { runtime: 'edge' }

const types = new Map([
  ['MUD-CLI.zip', 'application/zip'],
  ['release.json', 'application/json'],
  ['install.sh', 'text/plain; charset=utf-8'],
  ['agent.md', 'text/markdown; charset=utf-8'],
  ['SKILL.md', 'text/markdown; charset=utf-8'],
])

export default async function release(request) {
  const url = new URL(request.url)
  const asset = url.searchParams.get('file')
  const type = types.get(asset)
  if (!type) return new Response(null, { status: 404 })
  if (!['GET', 'HEAD'].includes(request.method)) return new Response(null, { status: 405 })
  const upstream = await fetch('https://github.com/Mergemat/mud/releases/latest/download/' + asset, {
    method: request.method,
    redirect: 'follow'
  })
  if (upstream.status !== 200) return new Response('Release unavailable', { status: 502 })
  return new Response(upstream.body, { headers: {
    'Content-Type': type,
    'Vary': 'Accept',
    'Cache-Control': 'public, max-age=0, must-revalidate',
    'Vercel-CDN-Cache-Control': 'public, s-maxage=60'
  } })
}
