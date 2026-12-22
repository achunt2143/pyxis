import { useState, useRef, useEffect } from 'react'
import { createRoot } from 'react-dom/client'
import { ThemeWrapper, RepanelStack, Repanel, ViewSelectButton, Checkbox, Input,
  Button, Header, NubbinDivider, Dropdown, Badge } from 'remochi'
import { initials, monogramFill } from 'sdk/marks'
import { waterdrop } from 'sdk/identity'

const observations = {
  Contacts: ['The person comes first', 'Choose a name and try Edit. The monogram holds its place as the details become fields. The directory stays in reach.'],
  Notes: ['A page for the words', 'Pick another note. The date sits beside the preview, and the title leads the page. Try typing a long paragraph to see where the lines turn.'],
  Tasks: ['Three panes, one task', 'Choose a list, open a task or check one off. The counts stay beside their lists. The coloured check carries the change.'],
}
const apps = Object.keys(observations)
const initial = location.hash.slice(1)
function Study() {
  const [app, change] = useState(apps.includes(initial) ? initial : 'Contacts')
  const [dark, theme] = useState(false)
  const [before, compare] = useState(false)
  const [compact, shrink] = useState(false)
  const mode = dark ? 'dark' : 'light'
  const [title,tip] = observations[app]
  const [visited,visit] = useState([app])
  function pick(a) {
    if (!visited.includes(a)) visit([...visited,a])
    change(a)
  }
  return <ThemeWrapper theme={mode} storageKey={null}>
    <main>
      <header className="mast">
        <div><small>Pyxis　/　Alpha 8</small><h1>Mochi in Pyxis</h1></div>
        <nav aria-label="Studies">{apps.map(a =>
          <button key={a} aria-pressed={a===app} onClick={()=>pick(a)}>{a}</button>)}</nav>
      </header>
      <div className="toolbar">
        <nav aria-label="Version">
          <button aria-pressed={before} onClick={()=>compare(true)}>Current</button>
          <button aria-pressed={!before} onClick={()=>compare(false)}>Study</button>
        </nav>
        <div className="right">
          <Button onClick={()=>{shrink(!compact);compare(false)}}>{compact?'Wide':'Compact'}</Button>
          <Button onClick={()=>theme(!dark)}>{dark?'Light':'Dark'}</Button>
        </div>
      </div>
      <div className={'frame'+(compact&&!before?' compact':'')}>
        {before && <img src={window.currentScreens[app][mode]} alt={app+' in the Alpha 8 development build'}/>}
        {visited.map(a => <section key={a} className="screen" hidden={a!==app||before} aria-label={a+' study'}>
          {a==='Contacts'? <Contacts/> : a==='Tasks'? <Tasks/> : <Notes/>}
        </section>)}
      </div>
      <aside>
        <h2>{before ? 'Current '+app : title}</h2>
        <p>{before?'This is a capture of the Alpha 8 build. Choose Study to try the alternative layout.':tip}</p>
      </aside>
      <footer className="foot">Layout study · Changes reset on reload. Copy uses your clipboard. <button onClick={()=>location.reload()}>Reset</button></footer>
    </main>
  </ThemeWrapper>
}

// Use the actual stack to preserve the sweep, grabber, transition and narrow behaviour.
function Stack({children,index,go,peek=276}) {
  return <RepanelStack peek={peek} activeIndex={index} onActiveIndexChange={go}
    keepPast={false} narrowFitWidth={children.length===3?790:640}>{children}</RepanelStack>
}
function Back({go,children}) {
  return <div className="back"><Button onClick={go}>{children}</Button></div>
}
function Row({active,children,onClick}) {
  return <button className="row" aria-pressed={active} onClick={onClick}>{children}</button>
}
function Search({query,setQuery,label}) {
  return <div className="search"><Input aria-label={label} placeholder="Search" value={query} type="search"
    onChange={e=>setQuery(e.target.value)} width="100%"/></div>
}
function Mark({name,size}) {
  return <span className="px-monogram" aria-hidden="true" style={{'--mark-size':size+'px',
    background:monogramFill(name),fontSize:size*.41,borderRadius:waterdrop(size)}}>{initials(name)}</span>
}
const people = [
  ['Alex Morgan','Art director','Cedar Grove','alex@example.com','+1 202 555 0104',true],
  ['Jo Reed','Illustrator','North Shore Studio','jo@example.com','+1 202 555 0133',false],
  ['Mira Chen','Landscape architect','North Shore Studio','mira@example.com','+1 202 555 0148',true],
  ['Nina Patel','Photographer','Greenway','nina@example.com','+1 202 555 0108',false],
  ['Noah Lee','Designer','Cedar Grove','noah@example.com','+1 202 555 0115',false],
].map(([name,job,company,email,phone,star],id)=>({name,job,company,email,phone,star,id,
  address:['8 Orchard Lane','17 Bay Road','24 Garden Street','52 Greenway','8 Orchard Lane'][id],
  birthday:['January 6','May 14','September 10','March 17','August 2'][id]}))
const contactFields = {name:'Name',job:'Job title',company:'Company',phone:'Phone',email:'Email',address:'Address',birthday:'Birthday'}
function Detail({field,value}) {
  const text=useRef(null)
  const [result,set]=useState('')
  useEffect(()=>{
    if (!result) return
    const timer=setTimeout(()=>set(''),1600)
    return ()=>clearTimeout(timer)
  },[result])
  async function copy() {
    try {
      await navigator.clipboard.writeText(value)
      set('Copied')
    } catch {
      const range=document.createRange()
      range.selectNodeContents(text.current)
      const selection=window.getSelection()
      selection.removeAllRanges()
      selection.addRange(range)
      set('Selected')
    }
  }
  return <div>
    <dt>{contactFields[field]}</dt>
    <dd ref={text}>{value}</dd>
    {field!=='birthday'&&<div className="copy"><Button onClick={copy} aria-label={(result||'Copy')+' '+contactFields[field]}>{result||'Copy'}</Button></div>}
  </div>
}
function Contacts() {
  const [list,set] = useState(people)
  const [id,select] = useState(2)
  const [index,go] = useState(1)
  const [query,search] = useState('')
  const [stars,filter] = useState(0)
  const [draft,edit] = useState(null)
  const c = list.find(person=>person.id===id)
  const shown = list.filter(p=>(!stars||p.star)&&[p.name,p.job,p.company,p.phone,p.email].join(' ').toLowerCase().includes(query.toLowerCase()))
    .sort((a,b)=>a.name.localeCompare(b.name))
  function save(e) {
    e.preventDefault()
    if (!draft.name.trim()) return
    const next = {...draft,name:draft.name.trim()}
    set([...list.filter(p=>p.id!==next.id),next])
    if(next.id!==id) {search('')}
    select(next.id)
    edit(null)
  }
  return <Stack index={index} go={go} peek={258}>
    <Repanel className="rail directory" peekLabel="Contacts">
      <div className="views"><ViewSelectButton role="radiogroup" aria-label="Show contacts"
        items={['All','Starred'].map((content,i)=>({content,active:i===stars}))}
        onSelect={(_,i)=>filter(i)}/></div>
      <Search query={query} setQuery={search} label="Find a contact"/>
      <div className="scroll">
        {!shown.length && <p className="empty">No contacts in this view.</p>}
        {shown.map((p,i)=><div key={p.id}>
          {p.name[0]!==shown[i-1]?.name[0] && <div className="letter">{p.name[0].toUpperCase()}</div>}
          <Row active={id===p.id} onClick={()=>{select(p.id);edit(null);go(1)}}>
            <Mark name={p.name} size={38}/><span className="person">{p.name}</span>
          </Row>
        </div>)}
      </div>
      <div className="ledge"><Button type="blue" onClick={()=>{
        edit({id:list.length,name:'',email:'',phone:'',company:'',job:'',address:'',birthday:'',star:!!stars});go(1)
      }}>New contact</Button></div>
    </Repanel>
    <Repanel className="page" peekLabel="Person">
      <Back go={()=>go(0)}>Contacts</Back>
      <div className="scroll" key={id+'-'+!!draft}>
        <div className="portrait">
          <Mark name={draft?.name??c.name} size={108}/>
          <div><h2>{draft?.name || (draft?'New contact':c.name)}</h2>
            <em>{[draft?.job??c.job,draft?.company??c.company].filter(Boolean).join('　·　')}</em>
          </div>
        </div>
        <NubbinDivider nubbin="up" nubbinOffset="86px"/>
        {draft?<form id="details" className="edit" onSubmit={save}>
          {Object.entries(contactFields).map(([key,label])=><label key={key}>{label}
            <Input width="100%" autoFocus={key==='name'} value={draft[key]} required={key==='name'}
              type={key==='email'?'email':key==='phone'?'tel':'text'}
              onChange={e=>edit({...draft,[key]:e.target.value})}/>
          </label>)}
        </form>:<dl className="contact-data">
          {['phone','email','address','birthday'].map(key=>c[key]&&<Detail key={key} field={key} value={c[key]}/>)}
          {!c.phone&&!c.email&&!c.address&&!c.birthday&&<p>Choose Edit to add details.</p>}
        </dl>}
      </div>
      <div className="ledge spread">{draft?<><Button onClick={()=>edit(null)}>Cancel</Button>
        <Button key="done" form="details" htmlType="submit" type="blue" disabled={!draft.name.trim()}>Done</Button></>:
        <><Button type={c.star?'blue':'normal'} onClick={()=>set(list.map(p=>p===c?{...p,star:!p.star}:p))}>{c.star?'Unstar':'Star'}</Button>
          <Button key="edit" onClick={()=>edit({...c})}>Edit</Button></>}</div>
    </Repanel>
  </Stack>
}

const notes = [
  ['Saturday picnic','Meet Mira at the boathouse around noon.\n\nBring sandwiches and the blue picnic blanket.','December 20','10:24 am'],
  ['Packing list','Rain jacket, walking shoes and a water bottle.\n\nLeave room in the bag for the camera.','December 20','9:05 am'],
  ['Trip ideas','Visit the new botanical garden. Walk back along the river before sunset.','December 18','Dec 18'],
  ['The winter garden','A row of silver birches. Blue chairs in the last patch of sunlight by the wall.','December 16','Dec 16'],
].map(([title,body,date,stamp],id)=>({id,title,body,date,stamp,earlier:stamp.startsWith('Dec')}))
function Notes() {
  const [items,set] = useState(notes)
  const [id,select] = useState(0)
  const [query,search] = useState('')
  const [index,go] = useState(1)
  const body = useRef(null)
  const note = items.find(n=>n.id===id)
  const shown = items.filter(n=>(n.title+' '+n.body).toLowerCase().includes(query.toLowerCase()))
  const ordered = [...shown].sort((a,b)=>Number(!!b.pinned)-Number(!!a.pinned))
  const words = note.body.match(/\S+/g)?.length||0
  function update(patch) { set(items.map(n=>n===note?{...note,...patch}:n)) }
  function add() {
    const n = {id:items.length,title:'',body:'',date:'Today',stamp:'Just now'}
    set([n,...items]);search('');select(n.id);go(1)
    requestAnimationFrame(()=>body.current?.focus({preventScroll:true}))
  }
  return <Stack index={index} go={go} peek={308}>
    <Repanel className="rail" peekLabel="Notes">
      <Header content="Notes"><Badge content={String(shown.length)}/></Header>
      <Search query={query} setQuery={search} label="Search notes"/>
      <div className="scroll">
        {!shown.length && <p className="empty">No matches</p>}
        {ordered.map((n,i)=><div key={n.id}>
          {i>0 && n.earlier && !n.pinned && (!ordered[i-1].earlier || ordered[i-1].pinned)&&<div className="older">Earlier</div>}
          <Row active={n.id===id} onClick={()=>{select(n.id);go(1)}}>
            <span className="preview">
              <span className="stamp">{n.pinned?"Pinned":n.stamp}</span>
              <strong>{n.title||n.body.split('\n')[0]||'New note'}</strong>
              <span className="excerpt">{n.title?n.body:n.body.split('\n').slice(1).join(' ')}</span>
            </span>
          </Row>
        </div>)}
      </div>
      <div className="ledge"><Button type="blue" onClick={add}>New note</Button></div>
    </Repanel>
    <Repanel className="page" peekLabel="Writing">
      <Back go={()=>go(0)}>Notes</Back>
      <div className="paper">
        <em>{note.date}</em>
        <input className="title" aria-label="Note title" placeholder="Add a title" value={note.title} onChange={e=>update({title:e.target.value})}/>
        <textarea key={id} ref={body} aria-label="Note body" placeholder="Write a note" value={note.body} onChange={e=>update({body:e.target.value})}/>
      </div>
      <div className="ledge spread"><em>{words} {words===1?'word':'words'}</em>
        <Button type={note.pinned?'blue':'normal'} onClick={()=>update({pinned:!note.pinned})}>{note.pinned?'Unpin':'Pin'}</Button>
      </div>
    </Repanel>
  </Stack>
}

const tasks = [
  ['Call Mira','Tomorrow','Medium','Inbox','Check the train times and confirm lunch.'],
  ['Reserve a table for Saturday evening','Today','High','Inbox','Ask for a seat near the window.'],
  ['Pick up invitations','Today','None','Inbox','',true],
  ['Review garden plans','Tomorrow','Low','Work','Look at the planting schedule.'],
  ['Pack the picnic basket','Saturday','None','Personal',''],
].map(([title,due,level,list,body,done=false],id)=>({id,title,due,level,list,body,done}))
const lists=['Inbox','Work','Personal']
const levels=['None','Low','Medium','High']
const days=['No date','Today','Tomorrow','Saturday']
const views = ['All tasks','Today','Upcoming','Completed']
function matches(t,view) {
  if (view==='All tasks') return true
  if (view==='Today') return !t.done&&t.due==='Today'
  if (view==='Upcoming') return !t.done&&['Tomorrow','Saturday'].includes(t.due)
  if (view==='Completed') return t.done
  return t.list===view
}
function Option({label,values,value,change}) {
  return <div className="option"><em>{label}</em><Dropdown aria-label={label} value={value}
    options={values.map(v=>({label:v,value:v}))} onChange={change}/></div>
}
function Tasks() {
  const [items,set] = useState(tasks)
  const [view,pick] = useState('All tasks')
  const [index,go] = useState(2)
  const [id,select] = useState(0)
  const [draft,type] = useState('')
  const current = items.find(t=>t.id===id)
  const visible = items.filter(t=>matches(t,view))
  function update(target,patch) {
    const next = items.map(t=>target===t?{...t,...patch}:t)
    set(next)
    if(target===current && !matches({...target,...patch},view)) {
      const first=next.find(t=>matches(t,view))
      select(first?.id)
      if(!first) go(1)
    }
  }
  function add(e) {
    e.preventDefault()
    if (!draft.trim()) return
    const task={title:draft.trim(),id:items.length,list:lists.includes(view)?view:'Inbox',level:'None',
      due:view==='Today'?'Today':view==='Upcoming'?'Tomorrow':'No date',done:false,body:''}
    set([task,...items]);type('');select(task.id);go(2)
    if(view==='Completed') pick('All tasks')
  }
  function place(v) {
    const count=items.filter(t=>matches(t,v)).length
    return <Row key={v} active={view===v} onClick={event=>{
      pick(v)
      const first=items.find(t=>matches(t,v))
      select(first?.id)
      const narrow=event.currentTarget.closest('.repanel').dataset.narrow==='true'
      go(narrow||!first?1:2)
    }}><em>{v}</em>{count>0&&<span className="number">{count}</span>}</Row>
  }
  return <Stack index={index} go={go} peek={252}>
    <Repanel className="rail places" peekLabel="Lists">
      <Header content="Tasks"/>
      <div className="scroll">
        <h3>Views</h3>{views.map(place)}
        <NubbinDivider nubbin="down"/>
        <h3>Lists</h3>{lists.map(place)}
      </div>
      <div className="ledge"><em>{items.filter(t=>!t.done).length} open　·　{items.filter(t=>t.done).length} done</em></div>
    </Repanel>
    <Repanel className="rail queue" peekLabel="Tasks">
      <Back go={()=>go(0)}>Lists</Back>
      <Header content={view}><Badge content={String(visible.length)}/></Header>
      <div className="scroll">
        {visible.map(t=><div key={t.id} className="todo" data-selected={id===t.id}>
          <Checkbox checked={t.done} aria-label={'Complete '+t.title} onChange={({checked})=>update(t,{done:checked})}/>
          <Row active={id===t.id} onClick={()=>{select(t.id);go(2)}}>
            <span className="preview"><strong className={t.done?'strike':''}>{t.title}</strong>
            <span className="excerpt">{t.done?'Completed':t.due}　·　{t.list}</span></span>
          </Row>
        </div>)}
        {!visible.length && <p className="empty">No tasks in this view.</p>}
      </div>
      <form className="ledge" onSubmit={add}>
        <Input placeholder="New task" aria-label="New task" value={draft} onChange={e=>type(e.target.value)}/>
        <Button type="blue" disabled={!draft.trim()} htmlType="submit">Add</Button>
      </form>
    </Repanel>
    <Repanel className="page task" peekLabel="Task details">
      <Back go={()=>go(1)}>Tasks</Back>
      {current && <>
        <div className="task-title">
          <h2 className={current.done?'strike':''}>{current.title}</h2>
        </div>
        <NubbinDivider nubbin="up" nubbinOffset="65px"/>
        <div className="scroll options">
          <Option label="Due" value={current.due} values={days} change={due=>update(current,{due})}/>
          <Option label="Priority" value={current.level} values={levels} change={level=>update(current,{level})}/>
          <Option label="List" value={current.list} values={lists} change={list=>update(current,{list})}/>
          <label><em>Notes</em><textarea key={id} value={current.body} placeholder="Add a note" onChange={e=>update(current,{body:e.target.value})}/></label>
        </div>
        <div className="ledge spread"><em>{current.done?'Completed':'Mark complete'}</em>
          <Checkbox aria-label="Task complete" checked={current.done} onChange={({checked})=>update(current,{done:checked})}/>
        </div>
      </>}
    </Repanel>
  </Stack>
}

createRoot(document.getElementById('root')).render(<Study/>)
