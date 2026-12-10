use leptos::prelude::*;
use verprax_brand as brand;

const NAV_SECTIONS: &[&str] = &[
    "Overview",
    "Projects",
    "Behaviour Map",
    "Workflows",
    "Runtime Explorer",
    "Scenarios",
    "Reality Replay",
    "Behaviour Contracts",
    "Comparisons",
    "Regressions",
    "Integrations",
    "Agent Connections",
    "Execution History",
    "Settings",
];

#[component]
pub fn VerpraxApp() -> impl IntoView {
    let cfg = brand::current();
    let (active_section, set_active_section) = signal("Overview".to_string());
    let (dark_mode, set_dark_mode) = signal(false);

    view! {
        <div class=move || if dark_mode.get() { "vpx-shell vpx-dark" } else { "vpx-shell vpx-light" }>
            <aside class="vpx-sidebar" aria-label="Primary Navigation">
                <div class="vpx-brand">
                    <strong>{cfg.brand.name.clone()}</strong>
                </div>
                <nav class="vpx-nav">
                    {NAV_SECTIONS.iter().map(|section| {
                        let label = (*section).to_string();
                        let click_label = label.clone();
                        let active_check = label.clone();
                        view! {
                            <button
                                type="button"
                                class=move || if active_section.get() == active_check { "vpx-nav-btn active" } else { "vpx-nav-btn" }
                                on:click=move |_| set_active_section.set(click_label.clone())
                            >
                                {label}
                            </button>
                        }
                    }).collect::<Vec<_>>()}
                </nav>
            </aside>
            <main class="vpx-main">
                <header class="vpx-topbar">
                    <h1>{move || active_section.get()}</h1>
                    <button
                        type="button"
                        on:click=move |_| set_dark_mode.update(|d| *d = !*d)
                    >
                        {move || if dark_mode.get() { "Switch to Light Theme" } else { "Switch to Dark Theme" }}
                    </button>
                </header>
                <section class="vpx-content">
                    <p>{cfg.brand.description.clone()}</p>
                </section>
            </main>
        </div>
    }
}
