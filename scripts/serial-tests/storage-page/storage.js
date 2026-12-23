// Counts its own launches in localStorage and IndexedDB, and says so in the title.
let local
try { local = Number(localStorage.getItem('n') || 0) + 1; localStorage.setItem('n', local) } catch (e) { local = e.name }
const open = indexedDB.open('n', 1)
open.onupgradeneeded = () => open.result.createObjectStore('n')
open.onerror = () => { document.title = `STORAGE local=${local} idb=${open.error.name}` }
open.onsuccess = () => {
  const store = open.result.transaction('n', 'readwrite').objectStore('n'), get = store.get('n')
  get.onsuccess = () => {
    const idb = (get.result || 0) + 1
    store.put(idb, 'n').onsuccess = () => { document.title = `STORAGE local=${local} idb=${idb}` }
  }
}
