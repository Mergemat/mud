import {hydrateRoot} from 'react-dom/client'
import {Home, type HomeData} from './pages/Home'

const page: HomeData = JSON.parse(document.getElementById('data')!.textContent!)
hydrateRoot(document.getElementById('root')!, <Home {...page}/>)
