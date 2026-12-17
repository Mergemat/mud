import {useState,useEffect,useRef,Fragment} from 'react'
import {Copy,Nav} from '../components/Shared'

type Topic = {id:string; chapter:string; title:string; heading:string; command:string; path:string; body:string}
export type DocsData = {kind:'docs'; topics:Topic[]}
const labels:Record<string,string> = {start:'Getting started',language:'Reference',html:'Optional'}

function Answer({topic,topics}:{topic:Topic;topics:Topic[]}) {
  const {id,body,command,path,heading}=topic
  const demo=id==='views-meter'||id==='start-knob-and-meter'
  // The HTML fragments are rendered from the checked, in-repo CLI manual at build time.
  const linked=body.replace(/<code>(mud [^<]+)<\/code>/g,(match,cmd)=>{
    const link=topics.find(t=>t.command.toLowerCase()===cmd.toLowerCase())
    return link ? '<code><a href="#'+link.id+'">'+cmd+'</a></code>' : match
  })
  return <section>
    <h2 id={id}>{heading}</h2>
    {id==='agents-start-with-the-sound' ? <div className="lookup">
      <a id="agent-link" href="agent.md">Agent instructions</a>
      <Copy target="agent-link" label="Copy agent link" text="Copy agent link"/>
    </div> : <div className="lookup">
      <code id={'cmd-'+id}>{command}</code><Copy target={'cmd-'+id} label={'Copy '+command}/>
      <a href={path}>Markdown</a>
    </div>}
    {demo && <a className="demo" href="Level.html" target="_blank" rel="noopener">Play Level ↗</a>}
    {linked.split(/(<pre><code[^>]*>[\s\S]*?<\/code><\/pre>)/).map((part,i)=>
      i%2 ? <div key={i} className="sample">
        <div id={'sample-'+i} dangerouslySetInnerHTML={{__html:part}}/>
        <Copy target={'sample-'+i} label="Copy code"/>
      </div> : <div key={i} dangerouslySetInnerHTML={{__html:part}}/>)}
    {demo && (id==='views-meter' ? <a href="#start-knob-and-meter">Open the processor code</a> : <a href="#views-meter">Open the editor code</a>)}
  </section>
}

function search(topics:Topic[], query:string) {
  if (!query) return []
  const terms=query.split(/[\s-]+/)
  return topics.map(t=>{
    const title=t.heading.toLowerCase()
    const text=[t.title,title,t.command,t.body.replace(/<[^>]+>/g,' ')].join(' ').toLowerCase()
    const score=title===query||t.command.toLowerCase()===query ? 5 : title.includes(query) ? 4 :
      terms.every(w=>title.includes(w)) ? 3 : text.includes(query) ? 2 : terms.every(w=>text.includes(w)) ? 1 : 0
    return {t,score}
  }).filter(x=>x.score).sort((a,b)=>b.score-a.score).map(x=>x.t)
}

export function Manual({topics}:DocsData) {
  const [topic,setTopic]=useState(topics[0])
  const [query,setQuery]=useState('')
  const field=useRef<HTMLInputElement>(null)
  const q=query.trim().toLowerCase(), hits=search(topics,q)
  const chapters=topics.filter((t,i)=>t.chapter!==topics[i-1]?.chapter)
  const current=topics.filter(t=>t.chapter===topic.chapter)
  const index=topics.indexOf(topic), prev=topics[index-1], next=topics[index+1]

  useEffect(()=>{
    function open(){
      const hash=location.hash.slice(1)
      const legacy=hash==='views-meters' ? 'html-html-meters' : hash.replace(/^views-/,'html-')
      setTopic(topics.find(t=>t.id===hash||t.chapter===hash)??topics.find(t=>t.id===legacy)??topics[0])
      setQuery('')
    }
    function shortcuts(e:KeyboardEvent){
      if (e.key==='/' && document.activeElement!==field.current && !e.metaKey && !e.ctrlKey){
        e.preventDefault()
        field.current?.focus()
      }
      if (e.key==='Escape'){setQuery('');field.current?.blur()}
    }
    open()
    window.addEventListener('hashchange',open)
    document.addEventListener('keydown',shortcuts)
    return ()=>{
      window.removeEventListener('hashchange',open)
      document.removeEventListener('keydown',shortcuts)
    }
  },[topics])
  useEffect(()=>{
    document.title=topic.heading+' · '+topic.title+' · MUD'
    document.querySelector('#topics [aria-current]')?.scrollIntoView({block:'nearest'})
    document.querySelector('#chapters [aria-current]')?.scrollIntoView({inline:'nearest',block:'nearest'})
    scrollTo(0,0)
  },[topic])
  function choose(t:Topic){
    setQuery('')
    field.current?.blur()
    location.hash=t.id
  }
  return <>
    <div className="sun"><Nav docs/></div>
    <main className="manual wrap">
      <aside>
        <div className="finder">
          <input type="search" id="find" ref={field} placeholder="Search docs" aria-label="Search docs" value={query}
            onChange={e=>setQuery(e.target.value)} onKeyDown={e=>{if(e.key==='Enter'&&hits[0])choose(hits[0])}}/><kbd>/</kbd>
        </div>
        {q ? <div id="results">{hits.length ? hits.map(t=>
          <a key={t.id} href={'#'+t.id} onClick={e=>{e.preventDefault();choose(t)}}>{t.title} / {t.heading}</a>) :
          'No matches. Try a command or parameter.'}</div> :
          <div id="chapters">{chapters.map(t=><Fragment key={t.id}>
            {labels[t.chapter] && <strong>{labels[t.chapter]}</strong>}
            <a href={'#'+t.chapter} aria-current={topic.chapter===t.chapter?'page':undefined}>{t.title}</a>
          </Fragment>)}</div>}
        <div className="resources"><a href="MUD-examples.zip">Example projects ↓</a><a href="llms.txt">Topic index for agents</a><a href="https://github.com/Mergemat/mud/blob/main/docs/MIGRATION.md">From Wave ↗</a></div>
      </aside>
      <div id="read">
        <div id="pick"><select aria-label="Choose a topic" value={'#'+topic.id} onChange={e=>location.hash=e.target.value}>
          {current.map(t=><option key={t.id} value={'#'+t.id}>{t.heading}</option>)}
        </select></div>
        <article><h1>{topic.title}</h1><Answer topic={topic} topics={topics} key={topic.id}/></article>
        <div id="turn">
          {prev&&<a href={'#'+prev.id}>← {prev.heading}</a>}
          {next&&<a className="next" href={'#'+next.id}>{next.heading} →</a>}
        </div>
      </div>
      <div id="topics"><strong>Topics</strong>{current.map(t=>
        <a key={t.id} href={'#'+t.id} aria-current={t===topic?'location':undefined}>{t.heading}</a>)}</div>
    </main>
  </>
}
