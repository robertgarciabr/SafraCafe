// SafraCafé - Core Client Script (Carregado com SRI e livre de 'unsafe-inline')

// 1. Configuração do Tailwind
if (window.tailwind) {
    window.tailwind.config = {
        theme: {
            extend: {
                colors: {
                    brand: {
                        50: '#f4fbf5',
                        100: '#e5f6e8',
                        500: '#15803d',
                        600: '#166534',
                        900: '#14532d',
                    }
                }
            }
        }
    };
}

// 2. Helper Global para Formatação Padrão de Datas em PT-BR (DD/MM/AAAA)
window.formatarDataBR = function(isoStr) {
    if (!isoStr || isoStr === '-' || isoStr === '--') return '--';
    const partes = String(isoStr).trim().split('T')[0].split('-');
    if (partes.length === 3 && partes[0].length === 4) {
        return partes[2] + '/' + partes[1] + '/' + partes[0];
    }
    return isoStr;
};

// 3. Service Worker Registration
if ('serviceWorker' in navigator) {
    window.addEventListener('load', () => {
        navigator.serviceWorker.register('/static/sw.js').catch(err => {
            console.error('ServiceWorker registration failed: ', err);
        });
    });
}

// 4. Lógica de offline sync com IndexedDB / localStorage
window.OfflineSync = {
    saveRecord(type, data) {
        const records = JSON.parse(localStorage.getItem('offline_records') || '[]');
        records.push({ type, data, ts: new Date().toISOString() });
        localStorage.setItem('offline_records', JSON.stringify(records));
        alert('Você está offline. Registro salvo localmente. Sincronização automática quando conectar.');
    },
    async sync() {
        if(!navigator.onLine) return;
        const records = JSON.parse(localStorage.getItem('offline_records') || '[]');
        if(records.length === 0) return;
        
        try {
            const token = localStorage.getItem('auth_token') || document.cookie.split('; ').find(row => row.startsWith('auth_token='))?.split('=')[1];
            if(!token) return;
            const res = await fetch('/api/sync', {
                method: 'POST',
                headers: {
                    'Content-Type': 'application/json',
                    'Authorization': `Bearer ${token}`
                },
                body: JSON.stringify({ records })
            });
            if(res.ok) {
                localStorage.removeItem('offline_records');
                console.log('Dados offline sincronizados!');
            }
        } catch (e) {
            console.error('Sync failed', e);
        }
    }
};

function updateConnectionBadge() {
    const badge = document.getElementById('connection-status-badge');
    const txt = document.getElementById('connection-status-text');
    if (!badge || !txt) return;
    if (navigator.onLine) {
        badge.className = 'inline-flex items-center gap-x-1.5 rounded-full px-2 py-0.5 text-xs font-medium text-emerald-700 bg-emerald-50 ring-1 ring-inset ring-emerald-600/20';
        if (badge.firstElementChild) badge.firstElementChild.className = 'h-1.5 w-1.5 rounded-full bg-emerald-500';
        txt.textContent = 'Online';
    } else {
        badge.className = 'inline-flex items-center gap-x-1.5 rounded-full px-2 py-0.5 text-xs font-medium text-amber-700 bg-amber-50 ring-1 ring-inset ring-amber-600/20';
        if (badge.firstElementChild) badge.firstElementChild.className = 'h-1.5 w-1.5 rounded-full bg-amber-500 animate-pulse';
        txt.textContent = 'Offline';
    }
}

window.addEventListener('online', () => {
    updateConnectionBadge();
    window.OfflineSync.sync();
});
window.addEventListener('offline', updateConnectionBadge);
updateConnectionBadge();

// 5. Interceptador HTMX para requisição offline
document.body.addEventListener('htmx:beforeRequest', function(evt) {
    if(!navigator.onLine && evt.detail.requestConfig.method === 'post') {
        evt.preventDefault();
        const path = evt.detail.requestConfig.path;
        let data = {};
        evt.detail.requestConfig.parameters.forEach((v, k) => { data[k] = v; });
        window.OfflineSync.saveRecord(path, data);
    }
});

// 6. Injeção de Token no HTMX
document.body.addEventListener('htmx:configRequest', function(evt) {
    const token = localStorage.getItem('auth_token') || document.cookie.split('; ').find(row => row.startsWith('auth_token='))?.split('=')[1];
    if (token) {
        evt.detail.headers['Authorization'] = 'Bearer ' + token;
    }
});

// 7. Menu Responsivo e Destaques
function atualizarMenuAtivo() {
    const path = window.location.pathname;
    const isAuthPage = path.startsWith('/login') || path.startsWith('/register');
    const mainNav = document.getElementById('main-nav-bar');
    const bottomNav = document.getElementById('mobile-bottom-bar');
    if (mainNav) mainNav.style.display = isAuthPage ? 'none' : '';
    if (bottomNav) bottomNav.style.display = isAuthPage ? 'none' : '';
    if (isAuthPage) return;

    document.querySelectorAll('.nav-link, .nav-link-mobile').forEach(function(link) {
        link.classList.remove('text-brand-700', 'font-semibold');
    });
    document.querySelectorAll('.nav-dropdown-btn').forEach(function(btn) {
        btn.classList.remove('border-brand-600', 'text-brand-700', 'font-semibold');
        btn.classList.add('border-transparent', 'text-slate-600');
    });
    document.querySelectorAll('.bottom-nav-item').forEach(function(item) {
        item.classList.remove('text-brand-600', 'font-bold');
        item.classList.add('text-slate-500');
    });

    document.querySelectorAll('.nav-link, .nav-link-mobile').forEach(function(link) {
        const href = link.getAttribute('href');
        if (!href) return;
        const isActive = href === '/' ? path === '/' : path.startsWith(href);
        if (isActive) {
            link.classList.add('text-brand-700', 'font-semibold');
            const dropdownParent = link.closest('.relative')?.querySelector('.nav-dropdown-btn');
            if (dropdownParent) {
                dropdownParent.classList.remove('border-transparent', 'text-slate-600');
                dropdownParent.classList.add('border-brand-600', 'text-brand-700', 'font-semibold');
            } else if (link.classList.contains('nav-link') && !link.closest('.relative')) {
                link.classList.remove('border-transparent', 'text-slate-600');
                link.classList.add('border-brand-600', 'text-brand-700', 'font-semibold');
            }
        }
    });

    document.querySelectorAll('.bottom-nav-item').forEach(function(item) {
        const href = item.getAttribute('href');
        if (!href) return;
        const isActive = href === '/' ? path === '/' : path.startsWith(href);
        if (isActive) {
            item.classList.remove('text-slate-500');
            item.classList.add('text-brand-600', 'font-bold');
        }
    });
}

atualizarMenuAtivo();
document.body.addEventListener('htmx:afterSettle', atualizarMenuAtivo);

// 8. Logout e Segurança de Sessão Multi-usuário
async function fazerLogout(motivo) {
    const token = localStorage.getItem('auth_token');
    if (token) {
        try {
            await fetch('/api/auth/logout', {
                method: 'POST',
                headers: {
                    'Authorization': 'Bearer ' + token,
                    'Content-Type': 'application/json'
                }
            });
        } catch (e) {
            console.warn('Erro ao notificar logout ao servidor:', e);
        }
    }
    localStorage.removeItem('auth_token');
    localStorage.removeItem('refresh_token');
    document.cookie = "auth_token=; path=/; max-age=0; expires=Thu, 01 Jan 1970 00:00:00 GMT";
    if (motivo) alert(motivo);
    window.location.href = '/login';
}

// 9. Monitor de inatividade (15 minutos)
(function() {
    const TEMPO_LIMITE_MS = 15 * 60 * 1000;
    let timerInatividade;

    function resetarTimer() {
        clearTimeout(timerInatividade);
        if (!window.location.pathname.startsWith('/login') && !window.location.pathname.startsWith('/register')) {
            timerInatividade = setTimeout(function() {
                fazerLogout('Sua sessão expirou por inatividade por motivos de segurança.');
            }, TEMPO_LIMITE_MS);
        }
    }

    ['mousedown', 'mousemove', 'keydown', 'scroll', 'touchstart', 'click'].forEach(function(evt) {
        window.addEventListener(evt, resetarTimer, { passive: true });
    });

    resetarTimer();
})();

// 10. Global HTMX UX: Redirecionamento e Tratamento de Erros
document.body.addEventListener('htmx:afterRequest', function(evt) {
    const path = evt.detail.requestConfig?.path || '';
    if (evt.detail.successful) {
        if (path === '/plots/api/plots') {
            window.location.href = '/plots';
        } else if (path === '/harvests/api/harvests') {
            window.location.href = '/harvests';
        } else if (path === '/costs/api/costs') {
            window.location.href = '/costs';
        }
    } else if (evt.detail.failed) {
        let msg = 'Ocorreu um erro ao processar a solicitação.';
        try {
            const res = JSON.parse(evt.detail.xhr.responseText);
            msg = res.error || res.message || res.description || msg;
        } catch (e) {}
        alert('Erro: ' + msg);
    }
});
