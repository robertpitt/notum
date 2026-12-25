#import <AppKit/AppKit.h>
#import <CoreGraphics/CoreGraphics.h>
#import <WebKit/WebKit.h>

// The document and bitmap context stay on the raster worker, separate from AppKit.
CGPDFDocumentRef notum_pdf_open(const uint8_t *bytes, size_t length) {
    CFDataRef data = CFDataCreate(NULL, bytes, length);
    if (!data) return NULL;
    CGDataProviderRef provider = CGDataProviderCreateWithCFData(data);
    CFRelease(data);
    if (!provider) return NULL;
    CGPDFDocumentRef pdf = CGPDFDocumentCreateWithProvider(provider);
    CGDataProviderRelease(provider);
    return pdf;
}

void notum_pdf_close(CGPDFDocumentRef pdf) {
    CGPDFDocumentRelease(pdf);
}

bool notum_pdf_render(CGPDFDocumentRef pdf, size_t index, uint8_t *rgba, size_t w, size_t h) {
    if (index < 1 || index > CGPDFDocumentGetNumberOfPages(pdf)) return false;
    CGPDFPageRef page = CGPDFDocumentGetPage(pdf, index);
    if (!page) return false;
    CGColorSpaceRef rgb = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
    if (!rgb) return false;
    CGContextRef context = CGBitmapContextCreate(rgba, w, h, 8, w * 4, rgb,
        kCGImageAlphaPremultipliedLast | kCGBitmapByteOrder32Big);
    CGColorSpaceRelease(rgb);
    if (!context) return false;
    CGRect bounds = CGRectMake(0, 0, w, h);
    CGContextConcatCTM(context, CGPDFPageGetDrawingTransform(page, kCGPDFMediaBox, bounds, 0, true));
    CGContextDrawPDFPage(context, page);
    CGContextRelease(context);
    return true;
}

@interface NotumArticleView : WKWebView<WKNavigationDelegate>
@end

@implementation NotumArticleView
- (void)webView:(WKWebView *)webView decidePolicyForNavigationAction:(WKNavigationAction *)action
        decisionHandler:(void (^)(WKNavigationActionPolicy))reply {
    // Only the initial loadHTMLString page and in-document fragment links.
    NSURL *url = action.request.URL;
    BOOL local = action.targetFrame.isMainFrame &&
        ([url.absoluteString isEqualToString:@"about:blank"] ||
         [url.absoluteString hasPrefix:@"about:blank#"]);
    reply(local ? WKNavigationActionPolicyAllow : WKNavigationActionPolicyCancel);
}
- (NSDragOperation)draggingEntered:(id<NSDraggingInfo>)sender { return NSDragOperationNone; }
@end

void *notum_article_new(void) {
    if (![NSThread isMainThread]) return NULL;
    WKWebViewConfiguration *config = [WKWebViewConfiguration new];
    config.websiteDataStore = WKWebsiteDataStore.nonPersistentDataStore;
    if (@available(macOS 11, *)) {
        config.defaultWebpagePreferences.allowsContentJavaScript = NO;
    } else {
        // Only this pre-11 API is available on older Intel Macs.
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wdeprecated-declarations"
        config.preferences.javaScriptEnabled = NO;
#pragma clang diagnostic pop
    }
    NotumArticleView *web = [[NotumArticleView alloc] initWithFrame:NSZeroRect configuration:config];
    web.navigationDelegate = web;
    web.allowsLinkPreview = NO;
    web.allowsMagnification = YES;
    return (__bridge_retained void *)web;
}

void notum_article_show(void *raw, void *parent, const double *frame, double zoom) {
    NotumArticleView *web = (__bridge NotumArticleView *)raw;
    NSView *host = (__bridge NSView *)parent;
    NSRect bounds = host.bounds;
    CGFloat top = host.isFlipped ? frame[1] : NSHeight(bounds) - frame[1] - frame[3];
    NSRect rect = NSMakeRect(frame[0], top, frame[2], frame[3]);
    if (!NSEqualRects(web.frame, rect)) web.frame = rect;
    if (web.superview != host) [host addSubview:web];
    if (@available(macOS 11, *)) {
        if (web.pageZoom != zoom) web.pageZoom = zoom;
    }
}

void notum_article_load(void *raw, const uint8_t *bytes, size_t length) {
    NotumArticleView *web = (__bridge NotumArticleView *)raw;
    NSString *article = [[NSString alloc] initWithBytes:bytes length:length encoding:NSUTF8StringEncoding];
    // The exporter also applies a restrictive CSP. This preview policy always
    // prohibits remote assets, forms, scripts and embedded browsing contexts.
    NSString *policy = @"<meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; "
                        "img-src data:; font-src data:; style-src 'unsafe-inline'; "
                        "base-uri 'none'; form-action 'none'\">";
    NSRange head = [article rangeOfString:@"<head>"];
    if (head.location == NSNotFound) return;
    NSMutableString *document = [article mutableCopy];
    [document insertString:policy atIndex:NSMaxRange(head)];
    [web loadHTMLString:document baseURL:nil];
}

void notum_article_detach(void *raw) {
    NotumArticleView *web = (__bridge NotumArticleView *)raw;
    if (web.superview) [web removeFromSuperview];
}

void notum_article_free(void *raw) {
    NotumArticleView *web = (__bridge_transfer NotumArticleView *)raw;
    [web stopLoading];
    [web removeFromSuperview];
}
