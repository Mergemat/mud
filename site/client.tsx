import {hydrateRoot} from 'react-dom/client'
import {App, type Page} from './App'

const page: Page = JSON.parse(document.getElementById('data')!.textContent!)
hydrateRoot(document.getElementById('root')!, <App page={page}/>)
