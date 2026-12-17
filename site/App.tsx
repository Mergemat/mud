import {Home, type HomeData} from './pages/Home'
import {Manual, type DocsData} from './pages/Manual'

export type Page = HomeData | DocsData

export function App({page}: {page: Page}) {
  return page.kind === 'docs' ? <Manual {...page}/> : <Home {...page}/>
}
