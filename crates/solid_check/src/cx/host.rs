//! What the host says the project builds (`solid_semantic::host`): [`CheckCx::render_config`],
//! and what it attests of Solid's packages ([`CheckCx::solid_host`]). Read from the analysis
//! options; no cell.

use crate::CheckCx;

impl<'c> CheckCx<'c, '_> {
    /// What the host says the project builds ([`solid_semantic::host::RenderConfig`]): a rule
    /// whose premise is a field reports only when the field is known.
    pub fn render_config(&self) -> &'c solid_semantic::host::RenderConfig {
        self.options.host.render
    }

    /// What the host attests of Solid's packages ([`solid_semantic::calls::Host`]): Solid 2.0.4
    /// by premise ([`Host::SOLID`](solid_semantic::calls::Host::SOLID)), with the bundler's
    /// aliases the host forwarded applied: a string alias that touches a Solid specifier, or any
    /// regular expression's, redirects every one ([`Host::aliased`](
    /// solid_semantic::calls::Host::aliased)), and then no Solid identity is proven. Unknown
    /// aliases keep the premise. [`CheckCx::calls`] does not apply them yet (its other readers'
    /// answers would change in every Vite project): a rule that proves an identity through it
    /// also asks this one.
    pub fn solid_host(&self) -> solid_semantic::calls::Host {
        use solid_semantic::host::Alias;
        let host = solid_semantic::calls::Host::SOLID;
        let Some(aliases) = self.render_config().aliases.known() else {
            return host;
        };
        let host = if aliases.iter().any(|alias| matches!(alias, Alias::Regex)) {
            host.regex_aliased()
        } else {
            host
        };
        host.aliased(aliases.iter().filter_map(|alias| match alias {
            Alias::Text { find, .. } => Some(find.as_str()),
            Alias::Regex => None,
        }))
    }
}
